//! Lossless animation encoders sharing the CLI's rendered RGBA frames.
use crate::output::OutputError;
use image::{ImageEncoder, RgbaImage};

/// Animation container. Both formats preserve eight-bit alpha and millisecond delays.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnimationFormat {
    /// Animated GIF with binary alpha and 10 ms timing.
    Gif,
    /// Animated PNG.
    #[default]
    Apng,
    /// Animated lossless WebP.
    Webp,
}

fn invalid(message: &str) -> OutputError {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message).into()
}

/// Encode full-canvas RGBA frames. `loop_anim` means infinite playback; false plays once.
/// Invalid dimensions, timing or frame counts return an error before producing output.
pub fn encode(
    frames: &[RgbaImage],
    durations: &[u32],
    loop_anim: bool,
    format: AnimationFormat,
) -> Result<Vec<u8>, OutputError> {
    let first = frames.first().ok_or_else(|| invalid("animation requires frames"))?;
    if frames.len() != durations.len()
        || durations.contains(&0)
        || first.width() == 0
        || first.height() == 0
        || frames.iter().any(|f| f.dimensions() != first.dimensions())
    {
        return Err(invalid(
            "animation requires equal nonempty canvases and one positive delay per frame",
        ));
    }
    match format {
        AnimationFormat::Gif => {
            if durations.iter().any(|d| d % 10 != 0 || *d > 655350) {
                return Err(invalid("GIF requires delays in 10 ms increments up to 655350 ms"));
            }
            let mut bytes = Vec::new();
            {
                use image::codecs::gif::{GifEncoder, Repeat};
                let mut encoder = GifEncoder::new(&mut bytes);
                encoder.set_repeat(if loop_anim { Repeat::Infinite } else { Repeat::Finite(0) })?;
                for (image, &ms) in frames.iter().zip(durations) {
                    encoder.encode_frame(image::Frame::from_parts(
                        image.clone(),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(ms, 1),
                    ))?;
                }
            }
            Ok(bytes)
        }
        AnimationFormat::Apng => encode_apng(frames, durations, loop_anim),
        AnimationFormat::Webp => encode_webp(frames, durations, loop_anim),
    }
}

fn encode_apng(
    frames: &[RgbaImage],
    durations: &[u32],
    loops: bool,
) -> Result<Vec<u8>, OutputError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, frames[0].width(), frames[0].height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let count = u32::try_from(frames.len()).map_err(|_| invalid("too many APNG frames"))?;
    let png_error = |e: png::EncodingError| std::io::Error::other(e);
    encoder.set_animated(count, if loops { 0 } else { 1 }).map_err(png_error)?;
    encoder.set_blend_op(png::BlendOp::Source).map_err(png_error)?;
    let mut writer = encoder.write_header().map_err(png_error)?;
    for (frame, &ms) in frames.iter().zip(durations) {
        let mut a = ms;
        let mut b = 1000;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let numerator = u16::try_from(ms / a)
            .map_err(|_| invalid("APNG delay cannot be represented exactly in milliseconds"))?;
        writer.set_frame_delay(numerator, (1000 / a) as u16).map_err(png_error)?;
        writer.write_image_data(frame.as_raw()).map_err(png_error)?;
    }
    writer.finish().map_err(png_error)?;
    Ok(bytes)
}

fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) -> Result<(), OutputError> {
    let len = u32::try_from(data.len()).map_err(|_| invalid("WebP chunk exceeds 4 GiB"))?;
    out.extend_from_slice(tag);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(data);
    if len % 2 != 0 {
        out.push(0);
    }
    Ok(())
}

fn uint24(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes()[..3]);
}

// RIFF ANIM/ANMF layout: https://developers.google.com/speed/webp/docs/riff_container
// Each frame replaces the entire canvas (no blending), preserving partial alpha.
fn encode_webp(
    frames: &[RgbaImage],
    durations: &[u32],
    loops: bool,
) -> Result<Vec<u8>, OutputError> {
    let (width, height) = frames[0].dimensions();
    if width > 16384 || height > 16384 || durations.iter().any(|&d| d > 0xff_ffff) {
        return Err(invalid("WebP requires dimensions <= 16384 and delays <= 16777215 ms"));
    }
    let mut body = b"WEBP".to_vec();
    let mut extended = vec![0x12, 0, 0, 0]; // alpha and animation flags
    uint24(&mut extended, width - 1);
    uint24(&mut extended, height - 1);
    chunk(&mut body, b"VP8X", &extended)?;
    let mut anim = vec![0; 4]; // transparent background
    anim.extend_from_slice(&(if loops { 0u16 } else { 1u16 }).to_le_bytes());
    chunk(&mut body, b"ANIM", &anim)?;
    for (image, &ms) in frames.iter().zip(durations) {
        let mut still = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut still).write_image(
            image.as_raw(),
            width,
            height,
            image::ColorType::Rgba8,
        )?;
        let mut frame = vec![0; 6]; // x and y offsets
        uint24(&mut frame, width - 1);
        uint24(&mut frame, height - 1);
        uint24(&mut frame, ms);
        frame.push(2); // replace, do not alpha-blend with the preceding frame
        frame.extend_from_slice(&still[12..]); // image crate's VP8L chunk, including padding
        chunk(&mut body, b"ANMF", &frame)?;
    }
    let len = u32::try_from(body.len()).map_err(|_| invalid("WebP animation exceeds 4 GiB"))?;
    if len > u32::MAX - 9 {
        return Err(invalid("WebP animation exceeds RIFF size limit"));
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&len.to_le_bytes());
    out.extend(body);
    Ok(out)
}

/// Render a named frame-array animation from source into lossless animation bytes.
/// Sprite and composition frames use the same scene renderer as the embedded APIs.
pub fn render_source(
    source: &str,
    name: &str,
    format: AnimationFormat,
    scale: u8,
) -> Result<Vec<u8>, String> {
    let parsed = crate::parser::parse_stream(std::io::Cursor::new(source));
    let (frames, durations, loops) = render_objects_frames(parsed.objects, name, scale)?;
    encode(&frames, &durations, loops, format).map_err(|e| e.to_string())
}

/// Render frame-array animation pixels and timing shared by embedded APIs.
pub(crate) fn render_objects_frames(
    objects: Vec<crate::models::TtpObject>,
    name: &str,
    scale: u8,
) -> Result<(Vec<RgbaImage>, Vec<u32>, bool), String> {
    use crate::models::TtpObject;
    let animation = objects
        .iter()
        .rev()
        .find_map(|obj| match obj {
            TtpObject::Animation(a) if a.name == name => Some(a.clone()),
            _ => None,
        })
        .ok_or_else(|| format!("No animation named '{name}'"))?;
    if animation.frames.is_empty() {
        return Err(format!("Animation '{name}' requires a nonempty frame array"));
    }
    let durations = animation
        .frame_durations_ms()?
        .unwrap_or_else(|| vec![animation.duration_ms(); animation.frames.len()]);
    let scene = crate::scene::prepare_scene(objects, Vec::new());
    let mut warnings = scene.warnings.clone();
    let frames = animation
        .frames
        .iter()
        .map(|name| {
            crate::scene::render_named(&scene, name, &mut warnings)
                .map(|image| crate::output::scale_image(image, scale))
                .ok_or_else(|| {
                    format!("Cannot render animation frame '{name}': {}", warnings.join("; "))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((frames, durations, animation.loops()))
}

/// Write a project's preview target using the configured container and scale.
pub(crate) fn build_preview(
    target: &crate::build::BuildTarget,
    scale: u32,
) -> Result<Vec<std::path::PathBuf>, String> {
    let source = target.sources.first().ok_or("animation preview requires a source")?;
    let text = std::fs::read_to_string(source).map_err(|e| e.to_string())?;
    let parsed = crate::parser::parse_stream(std::io::Cursor::new(&text));
    let name = parsed
        .objects
        .iter()
        .find_map(|o| match o {
            crate::models::TtpObject::Animation(a) => Some(a.name.as_str()),
            _ => None,
        })
        .ok_or("No animation found for preview")?;
    let format = match target.output.extension().and_then(|e| e.to_str()) {
        Some("webp") => AnimationFormat::Webp,
        Some("png") => AnimationFormat::Apng,
        _ => AnimationFormat::Gif,
    };
    let scale =
        u8::try_from(scale).ok().filter(|s| *s > 0).ok_or("preview_scale must be 1..=255")?;
    let bytes = render_source(&text, name, format, scale)?;
    if let Some(parent) = target.output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target.output, bytes).map_err(|e| e.to_string())?;
    Ok(vec![target.output.clone()])
}
