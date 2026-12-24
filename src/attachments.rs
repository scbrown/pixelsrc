//! Draw animation attachment chains without silently discarding unsupported settings.
use crate::models::{Attachment, FollowMode};
use image::RgbaImage;
use std::collections::{HashMap, HashSet};

pub(crate) fn validate(attachments: &[Attachment]) -> Result<(), String> {
    let mut names = HashSet::new();
    for attachment in attachments {
        let fail = |message: &str| format!("attachment '{}': {message}", attachment.name);
        if !names.insert(&attachment.name) {
            return Err(fail("duplicate name"));
        }
        if attachment.chain.is_empty() {
            return Err(fail("chain must contain at least one sprite"));
        }
        if !matches!(attachment.follow_mode(), FollowMode::Position) {
            return Err(fail("only position following is rendered; velocity and rotation following are not supported"));
        }
        if attachment.damping.is_some() || attachment.stiffness.is_some() {
            return Err(fail("damping and stiffness physics are not rendered; remove these fields for position/keyframed following"));
        }
        if let Some(keys) = &attachment.keyframes {
            if keys.is_empty() {
                return Err(fail("keyframes must not be empty"));
            }
            let mut positions = HashSet::new();
            for key in keys.keys() {
                let frame = key
                    .parse::<u32>()
                    .map_err(|_| fail("keyframe keys must be non-negative frame indices"))?;
                if !positions.insert(frame) {
                    return Err(fail("duplicate numeric keyframe index"));
                }
            }
        }
    }
    Ok(())
}

fn offset_at(attachment: &Attachment, frame: usize) -> [f64; 2] {
    let Some(keys) = &attachment.keyframes else { return [0., 0.] };
    // validate() has qualified every key before this helper runs.
    let mut entries: Vec<_> = keys
        .iter()
        .filter_map(|(key, value)| key.parse::<u32>().ok().map(|index| (index, value.offset)))
        .collect();
    entries.sort_by_key(|entry| entry.0);
    let mut left = (0, [0, 0]);
    for (index, value) in entries {
        if index as usize <= frame {
            left = (index, value);
            continue;
        }
        let t = (frame as f64 - left.0 as f64) / (index - left.0) as f64;
        return [
            left.1[0] as f64 + (value[0] as f64 - left.1[0] as f64) * t,
            left.1[1] as f64 + (value[1] as f64 - left.1[1] as f64) * t,
        ];
    }
    [left.1[0] as f64, left.1[1] as f64]
}

fn center(image: &RgbaImage) -> Option<[f64; 2]> {
    let (mut minx, mut miny, mut maxx, mut maxy) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[3] > 0 {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
    }
    (minx != u32::MAX)
        .then_some([(minx as f64 + maxx as f64) / 2., (miny as f64 + maxy as f64) / 2.])
}

/// Parent motion follows the visible bounding-box center; explicit attachment
/// keyframes override that inferred position. All frames retain the parent canvas.
pub(crate) fn apply(
    frames: &mut [RgbaImage],
    attachments: &[Attachment],
    scale: u8,
    mut resolve: impl FnMut(&str) -> Result<RgbaImage, String>,
) -> Result<(), String> {
    validate(attachments)?;
    if attachments.is_empty() || frames.is_empty() {
        return Ok(());
    }
    let mut cache = HashMap::new();
    for attachment in attachments {
        for name in &attachment.chain {
            if !cache.contains_key(name) {
                cache.insert(
                    name.clone(),
                    resolve(name)
                        .map_err(|error| format!("attachment '{}': {error}", attachment.name))?,
                );
            }
        }
    }
    let mut last = [0., 0.];
    let positions: Vec<_> = frames
        .iter()
        .map(|frame| {
            last = center(frame).unwrap_or(last);
            last
        })
        .collect();
    let first = positions[0];
    let width = frames.iter().map(RgbaImage::width).max().unwrap_or(1);
    let height = frames.iter().map(RgbaImage::height).max().unwrap_or(1);
    let mut ordered: Vec<_> = attachments.iter().collect();
    ordered.sort_by_key(|attachment| attachment.z_index());
    for (index, frame) in frames.iter_mut().enumerate() {
        let mut canvas = RgbaImage::new(width, height);
        let draw = |canvas: &mut RgbaImage, attachment: &Attachment| {
            for (segment, name) in attachment.chain.iter().enumerate() {
                let sample =
                    index.saturating_sub(segment.saturating_mul(attachment.delay() as usize));
                let movement = if attachment.is_keyframed() {
                    let offset = offset_at(attachment, sample);
                    [offset[0] * scale as f64, offset[1] * scale as f64]
                } else {
                    [positions[sample][0] - first[0], positions[sample][1] - first[1]]
                };
                let x = attachment.anchor[0] as f64 * scale as f64 + movement[0];
                let y = attachment.anchor[1] as f64 * scale as f64 + movement[1];
                image::imageops::overlay(canvas, &cache[name], x.round() as i64, y.round() as i64);
            }
        };
        for attachment in &ordered {
            if attachment.z_index() < 0 {
                draw(&mut canvas, attachment);
            }
        }
        image::imageops::overlay(&mut canvas, frame, 0, 0);
        for attachment in &ordered {
            if attachment.z_index() >= 0 {
                draw(&mut canvas, attachment);
            }
        }
        *frame = canvas;
    }
    Ok(())
}
