//! Sampling CSS keyframes into fixed-canvas, nearest-neighbor animation images.
use crate::models::{Animation, CssKeyframe, RegionKeyframe};
use crate::motion::{ease, parse_timing_function, Interpolation};
use crate::transforms::{parse_css_transform, CssTransform};
use image::RgbaImage;
use std::collections::BTreeMap;

/// One region's sampled state in one frame (see [`RegionKeyframe`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionPose {
    pub translate: [i32; 2],
    pub transform: Option<String>,
    pub opacity: f64,
    pub token: Option<String>,
}

/// Every animated region's state in one frame, by region name.
pub(crate) type Pose = BTreeMap<String, RegionPose>;

/// Parsed timeline shared by validation and rendering.
pub(crate) struct Timeline<'a> {
    entries: Vec<(f64, &'a CssKeyframe)>,
    easing: Interpolation,
    duration: u32,
}

impl<'a> Timeline<'a> {
    pub(crate) fn new(animation: &'a Animation) -> Result<Self, String> {
        let frames = animation.keyframes.as_ref().ok_or("missing keyframes")?;
        if frames.is_empty() {
            return Err("keyframes must not be empty".into());
        }
        if !animation.frames.is_empty()
            || animation.source.is_some()
            || animation.has_palette_cycle()
        {
            return Err("keyframes cannot be combined with frames, source or palette_cycle".into());
        }
        let duration = match &animation.duration {
            Some(value) => value
                .as_milliseconds()
                .filter(|v| *v > 0)
                .ok_or("keyframe duration must be positive")?,
            None => Animation::DEFAULT_DURATION_MS,
        };
        let easing =
            parse_timing_function(animation.timing_function.as_deref().unwrap_or("linear"))
                .map_err(|e| format!("invalid timing_function: {e}"))?;
        if let Interpolation::Bezier { p1, p2 } = &easing {
            if ![p1.0, p1.1, p2.0, p2.1].iter().all(|v| v.is_finite()) {
                return Err("timing_function control points must be finite".into());
            }
        }
        let mut entries = Vec::new();
        for (key, frame) in frames {
            let percent = match key.trim().to_lowercase().as_str() {
                "from" => 0.,
                "to" => 1.,
                value => value
                    .strip_suffix('%')
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .map(|v| v / 100.)
                    .ok_or_else(|| format!("invalid keyframe position '{key}'"))?,
            };
            if !percent.is_finite() || !(0.0..=1.0).contains(&percent) {
                return Err(format!("keyframe position '{key}' must be between 0% and 100%"));
            }
            if let Some(opacity) = frame.opacity {
                if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                    return Err(format!("keyframe '{key}' opacity must be between 0 and 1"));
                }
            }
            if let Some(transform) = &frame.transform {
                checked_transform(transform)?;
            }
            for (name, region) in frame.regions.iter().flatten() {
                if let Some(opacity) = region.opacity {
                    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                        return Err(format!(
                            "keyframe '{key}' region '{name}' opacity must be between 0 and 1"
                        ));
                    }
                }
                if let Some(transform) = &region.transform {
                    crate::region_transform::parse_region_transform(transform)
                        .map_err(|e| format!("keyframe '{key}' region '{name}' transform: {e}"))?;
                }
            }
            entries.push((percent, frame));
        }
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        if entries.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(
                "duplicate keyframe position (including from/0% and to/100% aliases)".into()
            );
        }
        if entries[0].0 != 0. || entries[0].1.sprite.is_none() {
            return Err("keyframes require a sprite at 0% (or from)".into());
        }
        Ok(Self { entries, easing, duration })
    }

    pub(crate) fn sprites(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|(_, frame)| frame.sprite.as_deref())
    }

    /// Names of every region any keyframe animates.
    pub(crate) fn regions(&self) -> std::collections::BTreeSet<&str> {
        self.entries
            .iter()
            .flat_map(|(_, frame)| frame.regions.iter().flatten().map(|(name, _)| name.as_str()))
            .collect()
    }

    fn region<'f>(frame: &'f CssKeyframe, name: &str) -> Option<&'f RegionKeyframe> {
        frame.regions.as_ref().and_then(|regions| regions.get(name))
    }

    // Discrete tracks hold the value of the last keyframe at or before t.
    fn held<T: Clone>(&self, t: f64, property: impl Fn(&CssKeyframe) -> Option<T>) -> Option<T> {
        self.entries.iter().rev().find_map(|(p, f)| if *p <= t { property(f) } else { None })
    }

    fn pose(&self, t: f64) -> Pose {
        self.regions()
            .into_iter()
            .map(|name| {
                let translate = self.value(
                    t,
                    [0., 0.],
                    |f| {
                        Self::region(f, name)?.translate.map(|v| [f64::from(v[0]), f64::from(v[1])])
                    },
                    |a, b, t| [lerp(a[0], b[0], t), lerp(a[1], b[1], t)],
                );
                let pose = RegionPose {
                    translate: [translate[0].round() as i32, translate[1].round() as i32],
                    transform: self.held(t, |f| Self::region(f, name)?.transform.clone()),
                    opacity: self
                        .value(t, 1., |f| Self::region(f, name)?.opacity, lerp)
                        .clamp(0., 1.),
                    token: self.held(t, |f| Self::region(f, name)?.token.clone()),
                };
                (name.to_string(), pose)
            })
            .collect()
    }

    // Sparse property tracks interpolate across only the keyframes defining that
    // property. A missing initial value uses its identity; the last value holds.
    fn value<T: Clone>(
        &self,
        t: f64,
        default: T,
        property: impl Fn(&CssKeyframe) -> Option<T>,
        mix: impl Fn(T, T, f64) -> T,
    ) -> T {
        let mut left = (0., default);
        for (percent, frame) in &self.entries {
            let Some(value) = property(frame) else { continue };
            if *percent <= t {
                left = (*percent, value);
                continue;
            }
            let progress = ease((t - left.0) / (percent - left.0), &self.easing);
            return mix(left.1, value, progress);
        }
        left.1
    }

    /// Render on the largest referenced sprite canvas; content outside it clips.
    ///
    /// `sprite` renders a sprite with a region pose applied (empty when the
    /// animation has no region keyframes). Identical (sprite, pose) pairs are
    /// rendered once.
    pub(crate) fn render(
        &self,
        fps: u32,
        mut sprite: impl FnMut(&str, &Pose) -> Result<RgbaImage, String>,
    ) -> Result<(Vec<RgbaImage>, Vec<u32>), String> {
        if !(1..=100).contains(&fps) {
            return Err("keyframe --fps must be between 1 and 100".into());
        }
        let count = (u64::from(self.duration) * u64::from(fps)).div_ceil(1000).max(1);
        if count > 10_000 {
            return Err("keyframe animation exceeds 10000 sampled frames".into());
        }
        // Sample every frame's sprite and pose first: the canvas is the largest
        // posed image, so a region moved past its sprite's edge is not clipped
        // by the canvas of a smaller sprite.
        let mut images = std::collections::HashMap::new();
        let mut frames = Vec::new();
        for index in 0..count {
            let millis = index * u64::from(self.duration) / count;
            let t = millis as f64 / f64::from(self.duration);
            let name = self
                .entries
                .iter()
                .rev()
                .find_map(|(p, f)| if *p <= t { f.sprite.as_deref() } else { None })
                .ok_or("no sprite at sample time")?;
            let pose = self.pose(t);
            let key = format!("{name}\u{0}{pose:?}");
            if !images.contains_key(&key) {
                images.insert(key.clone(), sprite(name, &pose)?);
            }
            frames.push((millis, t, key));
        }
        let width = images.values().map(RgbaImage::width).max().unwrap_or(1);
        let height = images.values().map(RgbaImage::height).max().unwrap_or(1);
        if u128::from(width) * u128::from(height) * 4 * u128::from(count) > 512 * 1024 * 1024 {
            return Err("keyframe samples exceed 512 MiB image budget".into());
        }
        let mut result = Vec::new();
        let mut delays = Vec::new();
        // Parsing was already checked in new(); retain the error if a future
        // parser changes rather than dropping a transform.
        let transforms: Vec<_> = self
            .entries
            .iter()
            .map(|(p, f)| Ok((*p, f.transform.as_deref().map(checked_transform).transpose()?)))
            .collect::<Result<_, String>>()?;
        for (index, (millis, t, key)) in frames.into_iter().enumerate() {
            let index = index as u64;
            let input = &images[&key];
            let offset = self.value(
                t,
                [0., 0.],
                |f| f.offset.map(|o| [f64::from(o[0]), f64::from(o[1])]),
                |a, b, t| [lerp(a[0], b[0], t), lerp(a[1], b[1], t)],
            );
            let opacity = self.value(t, 1., |f| f.opacity, lerp).clamp(0., 1.);
            let mut left = (0., CssTransform::default());
            let mut transform = left.1.clone();
            for (p, value) in &transforms {
                let Some(value) = value else { continue };
                if *p <= t {
                    left = (*p, value.clone());
                    transform = value.clone();
                    continue;
                }
                transform =
                    mix_transform(&left.1, value, ease((t - left.0) / (p - left.0), &self.easing));
                break;
            }
            result.push(raster(input, width, height, offset, opacity, &transform));
            let next = (index + 1) * u64::from(self.duration) / count;
            delays.push((next - millis) as u32);
        }
        Ok((result, delays))
    }
}

/// Apply one frame's region pose to a resolved sprite before rendering it.
///
/// Region dependents (`fill: "inside(...)"`, `except`, `within`) need no extra
/// work: the structured renderer resolves them from the posed regions.
pub(crate) fn apply_pose(
    resolved: &mut crate::registry::ResolvedSprite,
    pose: &Pose,
) -> Result<(), String> {
    if pose.is_empty() {
        return Ok(());
    }
    let sprite = resolved.name.clone();
    let regions = resolved
        .regions
        .as_mut()
        .ok_or_else(|| format!("keyframe regions need sprite '{sprite}' to have regions"))?;
    for (name, state) in pose {
        let region = regions.get_mut(name).ok_or_else(|| {
            format!("keyframe region '{name}' is not a region of sprite '{sprite}'")
        })?;
        let [x, y] = region.translate.unwrap_or([0, 0]);
        region.translate = Some([x + state.translate[0], y + state.translate[1]]);
        if let Some(transform) = &state.transform {
            region.transform = Some(transform.clone());
        }
        let mut color = match &state.token {
            Some(token) => resolved.palette.get(token).cloned().ok_or_else(|| {
                format!("keyframe region '{name}' token '{token}' is not in the palette of sprite '{sprite}'")
            })?,
            None => match resolved.palette.get(region.color_token(name)) {
                Some(color) => color.clone(),
                None => continue,
            },
        };
        if state.opacity < 1. {
            let rgba = crate::color::parse_color(&color)
                .map_err(|e| format!("keyframe region '{name}' color '{color}': {e}"))?;
            let alpha = (f64::from(rgba.0[3]) * state.opacity).round() as u8;
            color = format!("#{:02X}{:02X}{:02X}{:02X}", rgba.0[0], rgba.0[1], rgba.0[2], alpha);
        }
        // Other regions may use the same token, so this color gets a token of its
        // own. No file can define one with this name.
        let token = format!("\u{0}{name}");
        resolved.palette.insert(token.clone(), color);
        region.token = Some(token);
    }
    Ok(())
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn checked_transform(text: &str) -> Result<CssTransform, String> {
    let value = if text.trim() == "none" {
        CssTransform::default()
    } else {
        parse_css_transform(text).map_err(|e| e.to_string())?
    };
    let (sx, sy) = value.scale.unwrap_or((1., 1.));
    if !sx.is_finite() || !sy.is_finite() || sx <= 0. || sy <= 0. || sx > 64. || sy > 64. {
        return Err("keyframe scale factors must be finite, positive, and at most 64".into());
    }
    for v in [value.rotate, value.skew_x, value.skew_y].into_iter().flatten() {
        if !v.is_finite() {
            return Err("keyframe angles must be finite".into());
        }
    }
    Ok(value)
}
fn mix_transform(a: &CssTransform, b: &CssTransform, t: f64) -> CssTransform {
    let at = a.translate.unwrap_or((0, 0));
    let bt = b.translate.unwrap_or((0, 0));
    let ascale = a.scale.unwrap_or((1., 1.));
    let bs = b.scale.unwrap_or((1., 1.));
    CssTransform {
        translate: Some((
            lerp(at.0 as f64, bt.0 as f64, t).round() as i32,
            lerp(at.1 as f64, bt.1 as f64, t).round() as i32,
        )),
        rotate: Some(lerp(a.rotate.unwrap_or(0.), b.rotate.unwrap_or(0.), t)),
        scale: Some((lerp(ascale.0, bs.0, t), lerp(ascale.1, bs.1, t))),
        skew_x: Some(lerp(a.skew_x.unwrap_or(0.), b.skew_x.unwrap_or(0.), t)),
        skew_y: Some(lerp(a.skew_y.unwrap_or(0.), b.skew_y.unwrap_or(0.), t)),
        flip_x: a.flip_x,
        flip_y: a.flip_y,
    }
}
// Inverse affine mapping samples nearest pixel centers without holes. The
// transform origin is the sprite center; offset/translate move on the canvas.
fn raster(
    input: &RgbaImage,
    w: u32,
    h: u32,
    offset: [f64; 2],
    opacity: f64,
    tr: &CssTransform,
) -> RgbaImage {
    let mut output = RgbaImage::new(w, h);
    let (mut sx, mut sy) = tr.scale.unwrap_or((1., 1.));
    if tr.flip_x {
        sx = -sx;
    }
    if tr.flip_y {
        sy = -sy;
    }
    let kx = tr.skew_x.unwrap_or(0.).to_radians().tan();
    let ky = tr.skew_y.unwrap_or(0.).to_radians().tan();
    let (sin, cos) = tr.rotate.unwrap_or(0.).to_radians().sin_cos();
    let (a, b, c, d) = (
        sx * (cos - sin * ky),
        sy * (cos * kx - sin),
        sx * (sin + cos * ky),
        sy * (sin * kx + cos),
    );
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return output;
    }
    let (tx, ty) = tr.translate.unwrap_or((0, 0));
    let cx = input.width() as f64 / 2.;
    let cy = input.height() as f64 / 2.;
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let dx = x as f64 + 0.5 - cx - offset[0] - tx as f64;
        let dy = y as f64 + 0.5 - cy - offset[1] - ty as f64;
        let ix = ((d * dx - b * dy) / det + cx).floor();
        let iy = ((-c * dx + a * dy) / det + cy).floor();
        if ix >= 0. && iy >= 0. && ix < input.width() as f64 && iy < input.height() as f64 {
            *pixel = *input.get_pixel(ix as u32, iy as u32);
            pixel.0[3] = (pixel.0[3] as f64 * opacity).round() as u8;
        }
    }
    output
}
