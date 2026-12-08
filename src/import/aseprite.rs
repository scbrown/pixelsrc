//! Aseprite (`.aseprite` / `.ase`) import.
//!
//! Reads the layers and frames of an Aseprite file, flattens the visible layers
//! of each frame, and converts the frames into pixelsrc sprites that share one
//! palette, with the frames as an animation. Frame durations and tags carry over.
//!
//! Supported: RGBA, grayscale and indexed color modes; raw, compressed and
//! linked cels; layer and cel opacity; hidden layers and groups; cel z-index.
//! Refused with a clear message, rather than imported with wrong pixels:
//! tilemap layers, blend modes other than normal, and group opacity.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use image::{DynamicImage, Rgba, RgbaImage};

/// Largest canvas accepted, in pixels per frame.
const MAX_PIXELS: usize = 4096 * 4096;
/// Largest number of frames accepted.
const MAX_FRAMES: usize = 4096;
/// Largest total of decoded pixels across all frames (canvases, the stacked
/// sheet and cel data are each bounded by this many pixels).
const MAX_TOTAL_PIXELS: usize = 64 * 1024 * 1024;

const HEADER_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;

/// Legacy palette with 8-bit channels.
const CHUNK_OLD_PALETTE: u16 = 0x0004;
/// Legacy palette with 6-bit channels (0..63).
const CHUNK_OLD_PALETTE_6BIT: u16 = 0x0011;
const CHUNK_LAYER: u16 = 0x2004;
const CHUNK_CEL: u16 = 0x2005;
const CHUNK_TAGS: u16 = 0x2018;
const CHUNK_PALETTE: u16 = 0x2019;

const LAYER_VISIBLE: u16 = 1;
const LAYER_BACKGROUND: u16 = 8;
const LAYER_REFERENCE: u16 = 64;

const LAYER_NORMAL: u16 = 0;
const LAYER_GROUP: u16 = 1;
const LAYER_TILEMAP: u16 = 2;

/// Is this an Aseprite file, by extension or by its header magic number?
pub fn is_aseprite(path: &Path, bytes: &[u8]) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("aseprite") || e.eq_ignore_ascii_case("ase"))
        || (bytes.len() >= 6 && u16::from_le_bytes([bytes[4], bytes[5]]) == HEADER_MAGIC)
}

/// A decoded Aseprite file: flattened frames and tags.
#[derive(Debug, Clone)]
pub struct AsepriteFile {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<AsepriteFrame>,
    pub tags: Vec<AsepriteTag>,
}

/// One flattened frame.
#[derive(Debug, Clone)]
pub struct AsepriteFrame {
    /// Frame duration in milliseconds.
    pub duration_ms: u32,
    pub image: RgbaImage,
}

/// A frame tag (an animation range).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsepriteTag {
    pub name: String,
    pub from: usize,
    pub to: usize,
    /// 0 forward, 1 reverse, 2 ping-pong, 3 ping-pong reverse.
    pub direction: u8,
}

impl AsepriteTag {
    /// The frame indices this tag plays, in order, one loop.
    pub fn frame_order(&self) -> Vec<usize> {
        let forward: Vec<usize> = (self.from..=self.to).collect();
        let mut backward = forward.clone();
        backward.reverse();
        let inner = |v: &[usize]| v[1..v.len().saturating_sub(1).max(1)].to_vec();
        match self.direction {
            1 => backward,
            2 if forward.len() > 2 => [forward.clone(), inner(&backward)].concat(),
            3 if forward.len() > 2 => [backward.clone(), inner(&forward)].concat(),
            3 => backward,
            _ => forward,
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or_else(|| {
            format!("truncated Aseprite data (needed {} bytes at offset {})", n, self.pos)
        })?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    fn skip(&mut self, n: usize) -> Result<(), String> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn string(&mut self) -> Result<String, String> {
        let len = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
    fn rest(&mut self) -> &'a [u8] {
        let slice = &self.data[self.pos..];
        self.pos = self.data.len();
        slice
    }
}

#[derive(Debug, Clone)]
struct Layer {
    name: String,
    flags: u16,
    kind: u16,
    child_level: u16,
    blend: u16,
    opacity: u8,
}

#[derive(Debug, Clone)]
enum CelData {
    Image { width: u32, height: u32, pixels: Vec<u8> },
    Linked(usize),
    Tilemap,
}

#[derive(Debug, Clone)]
struct Cel {
    layer: usize,
    x: i32,
    y: i32,
    opacity: u8,
    z: i32,
    data: CelData,
}

/// Decode an Aseprite file and flatten each frame.
pub fn decode(bytes: &[u8]) -> Result<AsepriteFile, String> {
    let mut r = Reader::new(bytes);
    let _file_size = r.u32()?;
    if r.u16()? != HEADER_MAGIC {
        return Err("not an Aseprite file (bad header magic number)".to_string());
    }
    let frame_count = r.u16()? as usize;
    let width = r.u16()? as u32;
    let height = r.u16()? as u32;
    let depth = r.u16()?;
    let header_flags = r.u32()?;
    let _speed = r.u16()?;
    r.skip(8)?;
    let transparent_index = r.u8()?;
    r.skip(3)?;
    let _colors = r.u16()?;
    r.skip(128 - r.pos)?;

    if width == 0 || height == 0 {
        return Err("the Aseprite canvas is empty (zero width or height)".to_string());
    }
    if (width as usize) * (height as usize) > MAX_PIXELS {
        return Err(format!("the Aseprite canvas {}x{} is too large to import", width, height));
    }
    if frame_count == 0 || frame_count > MAX_FRAMES {
        return Err(format!("unsupported Aseprite frame count {}", frame_count));
    }
    // u64 so the budget cannot wrap on 32-bit targets such as wasm32.
    let total = width as u64 * height as u64 * frame_count as u64;
    if total > MAX_TOTAL_PIXELS as u64 {
        return Err(format!(
            "the Aseprite file is too large to import: {} frames of {}x{} is {} pixels, over the {} limit",
            frame_count, width, height, total, MAX_TOTAL_PIXELS
        ));
    }
    let bpp = match depth {
        32 => 4,
        16 => 2,
        8 => 1,
        other => return Err(format!("unsupported Aseprite color depth {} bits", other)),
    };
    let layer_opacity_valid = header_flags & 1 != 0;
    let layers_have_uuid = header_flags & 4 != 0;

    let mut layers: Vec<Layer> = Vec::new();
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut new_palette_seen = false;
    let mut tags: Vec<AsepriteTag> = Vec::new();
    let mut frame_cels: Vec<Vec<Cel>> = Vec::with_capacity(frame_count);
    let mut durations: Vec<u32> = Vec::with_capacity(frame_count);
    let mut frame_palettes: Vec<Vec<[u8; 4]>> = Vec::with_capacity(frame_count);
    // Decoded cel bytes so far, bounded so many small cels cannot add up.
    let mut cel_bytes: u64 = 0;

    for frame_index in 0..frame_count {
        let frame_start = r.pos;
        let frame_size = r.u32()? as usize;
        if r.u16()? != FRAME_MAGIC {
            return Err(format!("frame {} has a bad magic number", frame_index));
        }
        let old_chunks = r.u16()? as usize;
        let duration = r.u16()? as u32;
        r.skip(2)?;
        let new_chunks = r.u32()? as usize;
        let chunks = if new_chunks == 0 { old_chunks } else { new_chunks };
        let frame_end = frame_start
            .checked_add(frame_size)
            .filter(|&e| e <= bytes.len() && frame_size >= 16)
            .ok_or_else(|| format!("frame {} is truncated", frame_index))?;

        let mut cels = Vec::new();
        for _ in 0..chunks {
            if r.pos >= frame_end {
                break;
            }
            let chunk_start = r.pos;
            let chunk_size = r.u32()? as usize;
            let kind = r.u16()?;
            let chunk_end = chunk_start
                .checked_add(chunk_size)
                .filter(|&e| e <= frame_end && chunk_size >= 6)
                .ok_or_else(|| {
                    format!("frame {}: chunk 0x{:04X} is truncated", frame_index, kind)
                })?;
            let mut c = Reader::new(&bytes[r.pos..chunk_end]);
            match kind {
                CHUNK_LAYER => {
                    let flags = c.u16()?;
                    let layer_kind = c.u16()?;
                    let child_level = c.u16()?;
                    c.skip(4)?;
                    let blend = c.u16()?;
                    let opacity = c.u8()?;
                    c.skip(3)?;
                    let name = c.string()?;
                    if layers_have_uuid {
                        // A tilemap layer stores its tileset index before the UUID.
                        if layer_kind == LAYER_TILEMAP {
                            c.skip(4)?;
                        }
                        c.skip(16)?;
                    }
                    layers.push(Layer {
                        name,
                        flags,
                        kind: layer_kind,
                        child_level,
                        blend,
                        opacity: if layer_opacity_valid { opacity } else { 255 },
                    });
                }
                CHUNK_CEL => {
                    let layer = c.u16()? as usize;
                    let x = c.i16()? as i32;
                    let y = c.i16()? as i32;
                    let opacity = c.u8()?;
                    let cel_type = c.u16()?;
                    let z = c.i16()? as i32;
                    c.skip(5)?;
                    let data = match cel_type {
                        0 | 2 => {
                            let w = c.u16()? as u32;
                            let h = c.u16()? as u32;
                            // Check the dimensions in u64 before any usize product.
                            if w as u64 * h as u64 > MAX_PIXELS as u64 {
                                return Err(format!("frame {}: a cel is too large", frame_index));
                            }
                            let expected = (w as usize) * (h as usize) * bpp;
                            cel_bytes += expected as u64;
                            if cel_bytes > MAX_TOTAL_PIXELS as u64 * 4 {
                                return Err(format!(
                                    "frame {}: the cels hold more pixel data than the import limit",
                                    frame_index
                                ));
                            }
                            let pixels = if cel_type == 0 {
                                c.take(expected)?.to_vec()
                            } else {
                                miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                                    c.rest(),
                                    expected,
                                )
                                .map_err(|e| {
                                    format!(
                                        "frame {}: cannot decompress a cel: {:?}",
                                        frame_index, e.status
                                    )
                                })?
                            };
                            if pixels.len() != expected {
                                return Err(format!(
                                    "frame {}: a cel has {} bytes of pixels, expected {}",
                                    frame_index,
                                    pixels.len(),
                                    expected
                                ));
                            }
                            CelData::Image { width: w, height: h, pixels }
                        }
                        1 => CelData::Linked(c.u16()? as usize),
                        // Tilemap cels belong to tilemap layers, which are refused
                        // when visible and skipped when hidden.
                        3 => CelData::Tilemap,
                        other => {
                            return Err(format!(
                                "frame {}: unsupported cel type {}",
                                frame_index, other
                            ))
                        }
                    };
                    cels.push(Cel { layer, x, y, opacity, z, data });
                }
                CHUNK_PALETTE => {
                    new_palette_seen = true;
                    let size = c.u32()? as usize;
                    let first = c.u32()? as usize;
                    let last = c.u32()? as usize;
                    c.skip(8)?;
                    if size > 256 || first > last || last >= 256 {
                        return Err("the Aseprite palette is malformed".to_string());
                    }
                    if palette.len() < size {
                        palette.resize(size, [0, 0, 0, 255]);
                    }
                    for entry in palette.iter_mut().take(last + 1).skip(first) {
                        let flags = c.u16()?;
                        let rgba = c.take(4)?;
                        *entry = [rgba[0], rgba[1], rgba[2], rgba[3]];
                        if flags & 1 != 0 {
                            c.string()?;
                        }
                    }
                }
                CHUNK_OLD_PALETTE | CHUNK_OLD_PALETTE_6BIT if !new_palette_seen => {
                    let six_bit = kind == CHUNK_OLD_PALETTE_6BIT;
                    let packets = c.u16()?;
                    let mut index = 0usize;
                    for _ in 0..packets {
                        index += c.u8()? as usize;
                        let count = match c.u8()? {
                            0 => 256,
                            n => n as usize,
                        };
                        for _ in 0..count {
                            let rgb = c.take(3)?;
                            if index < 256 {
                                if palette.len() <= index {
                                    palette.resize(index + 1, [0, 0, 0, 255]);
                                }
                                let ch = |v: u8| if six_bit { scale_6bit(v) } else { v };
                                palette[index] = [ch(rgb[0]), ch(rgb[1]), ch(rgb[2]), 255];
                            }
                            index += 1;
                        }
                    }
                }
                CHUNK_TAGS => {
                    let count = c.u16()?;
                    c.skip(8)?;
                    for _ in 0..count {
                        let from = c.u16()? as usize;
                        let to = c.u16()? as usize;
                        let direction = c.u8()?;
                        c.skip(2 + 6 + 3 + 1)?;
                        let name = c.string()?;
                        if from > to || to >= frame_count {
                            return Err(format!(
                                "tag '{}' covers frames {}..{} outside the {} frames",
                                name, from, to, frame_count
                            ));
                        }
                        tags.push(AsepriteTag { name, from, to, direction });
                    }
                }
                // Color profile, tilesets, slices, user data and others carry
                // nothing the flattened frames need.
                _ => {}
            }
            r.pos = chunk_end;
        }
        r.pos = frame_end;
        frame_cels.push(cels);
        durations.push(duration);
        // Palette chunks apply from their frame onward.
        frame_palettes.push(palette.clone());
    }

    let visible = effective_visibility(&layers)?;

    let mut frames = Vec::with_capacity(frame_count);
    for (frame_index, cels) in frame_cels.iter().enumerate() {
        // A linked cel shares its target's pixels; its position, opacity and
        // z-index are its own (Aseprite's decoder copies the cel when they differ).
        let mut resolved: Vec<(&Cel, &CelData)> = Vec::new();
        for cel in cels {
            let data = resolve_link(&frame_cels, cel, frame_index)?;
            resolved.push((cel, data));
        }
        let palette = &frame_palettes[frame_index];
        // Aseprite draws cels by layer index plus z-index, ties by z-index.
        resolved.sort_by_key(|(cel, _)| (cel.layer as i32 + cel.z, cel.z));

        let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
        for (cel, data) in resolved {
            let Some(layer) = layers.get(cel.layer) else {
                return Err(format!(
                    "frame {}: a cel refers to layer {} which does not exist",
                    frame_index, cel.layer
                ));
            };
            if !visible[cel.layer] {
                continue;
            }
            let CelData::Image { width: cw, height: ch, pixels } = data else { continue };
            let background = layer.flags & LAYER_BACKGROUND != 0;
            for cy in 0..*ch {
                for cx in 0..*cw {
                    let (x, y) = (cel.x + cx as i32, cel.y + cy as i32);
                    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                        continue;
                    }
                    let i = ((cy * cw + cx) as usize) * bpp;
                    let mut px = match bpp {
                        4 => [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]],
                        2 => [pixels[i], pixels[i], pixels[i], pixels[i + 1]],
                        _ => {
                            let index = pixels[i];
                            if index == transparent_index && !background {
                                [0, 0, 0, 0]
                            } else {
                                *palette.get(index as usize).ok_or_else(|| {
                                    format!(
                                        "frame {}: color index {} is not in the palette",
                                        frame_index, index
                                    )
                                })?
                            }
                        }
                    };
                    px[3] = mul8(px[3], mul8(cel.opacity, layer.opacity));
                    let dst = canvas.get_pixel_mut(x as u32, y as u32);
                    *dst = Rgba(over(px, dst.0));
                }
            }
        }
        frames.push(AsepriteFrame { duration_ms: durations[frame_index], image: canvas });
    }

    Ok(AsepriteFile { width, height, frames, tags })
}

/// The pixels of a cel, following linked cels (transitively, refusing cycles)
/// to the cel on the same layer that holds the image.
fn resolve_link<'a>(
    frame_cels: &'a [Vec<Cel>],
    cel: &'a Cel,
    frame_index: usize,
) -> Result<&'a CelData, String> {
    let mut data = &cel.data;
    let mut hops = 0;
    while let CelData::Linked(target) = data {
        hops += 1;
        if hops > frame_cels.len() {
            return Err(format!("frame {}: linked cels form a cycle", frame_index));
        }
        data = frame_cels
            .get(*target)
            .and_then(|other| other.iter().find(|o| o.layer == cel.layer))
            .map(|o| &o.data)
            .ok_or_else(|| {
                format!(
                    "frame {}: a linked cel points at frame {} with no cel on its layer",
                    frame_index, target
                )
            })?;
    }
    Ok(data)
}

/// Which layers draw: visible themselves and inside visible groups. Refuses
/// visible features that cannot be flattened faithfully.
fn effective_visibility(layers: &[Layer]) -> Result<Vec<bool>, String> {
    let mut out = Vec::with_capacity(layers.len());
    // Visibility of the enclosing group at each child level.
    let mut groups: Vec<bool> = Vec::new();
    for layer in layers {
        let level = layer.child_level as usize;
        groups.truncate(level);
        let parent_visible = groups.iter().all(|v| *v);
        let shown = parent_visible
            && layer.flags & LAYER_VISIBLE != 0
            && layer.flags & LAYER_REFERENCE == 0;
        if shown {
            match layer.kind {
                LAYER_TILEMAP => {
                    return Err(format!(
                        "layer '{}' is a tilemap layer; Aseprite tilemaps are not supported",
                        layer.name
                    ))
                }
                LAYER_GROUP if layer.opacity != 255 || layer.blend != 0 => {
                    return Err(format!(
                        "group '{}' has its own opacity or blend mode, which cannot be flattened faithfully; set it to normal at 100%",
                        layer.name
                    ))
                }
                LAYER_NORMAL if layer.blend != 0 => {
                    return Err(format!(
                        "layer '{}' uses blend mode {}; only the normal blend mode is supported",
                        layer.name,
                        blend_name(layer.blend)
                    ))
                }
                LAYER_GROUP | LAYER_NORMAL => {}
                other => {
                    return Err(format!("layer '{}' has unsupported type {}", layer.name, other))
                }
            }
        }
        if layer.kind == LAYER_GROUP {
            if groups.len() < level {
                groups.resize(level, true);
            }
            groups.push(shown);
        }
        out.push(shown && layer.kind != LAYER_GROUP);
    }
    Ok(out)
}

fn blend_name(mode: u16) -> String {
    const NAMES: [&str; 19] = [
        "normal",
        "multiply",
        "screen",
        "overlay",
        "darken",
        "lighten",
        "color dodge",
        "color burn",
        "hard light",
        "soft light",
        "difference",
        "exclusion",
        "hue",
        "saturation",
        "color",
        "luminosity",
        "addition",
        "subtract",
        "divide",
    ];
    NAMES.get(mode as usize).map_or_else(|| format!("#{}", mode), |n| (*n).to_string())
}

/// A 6-bit legacy palette channel (0..63) as 8 bits, as Aseprite scales it.
fn scale_6bit(v: u8) -> u8 {
    let v = v & 0x3F;
    (v << 2) | (v >> 4)
}

/// Aseprite's rounded 8-bit multiply (`MUL_UN8`).
fn mul8(a: u8, b: u8) -> u8 {
    let t = a as u32 * b as u32 + 0x80;
    (((t >> 8) + t) >> 8) as u8
}

/// Aseprite's normal blend (`rgba_blender_normal`) with full opacity: the
/// source alpha already carries the cel and layer opacity.
fn over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    if dst[3] == 0 {
        return src;
    }
    if src[3] == 0 {
        return dst;
    }
    let sa = src[3] as i32;
    let ba = dst[3] as i32;
    let ra = sa + ba - mul8(dst[3], src[3]) as i32;
    let ch = |i: usize| {
        let (b, s) = (dst[i] as i32, src[i] as i32);
        (b + (s - b) * sa / ra) as u8
    };
    [ch(0), ch(1), ch(2), ra as u8]
}

/// The result of importing an Aseprite file.
#[derive(Debug, Clone)]
pub struct AsepriteImport {
    /// Pixelsrc JSONL: a palette, one sprite per frame, and animations.
    pub jsonl: String,
    pub width: u32,
    pub height: u32,
    pub frames: usize,
    pub colors: usize,
}

/// Import an Aseprite file into pixelsrc JSONL.
///
/// Frames share one palette, quantized with the PNG import path to at most
/// `max_colors`. A single frame becomes one sprite named `name`; several
/// become `name_0`, `name_1`, ... and an animation `name` over all frames,
/// plus one animation `name_<tag>` per tag.
pub fn import_aseprite(
    bytes: &[u8],
    name: &str,
    max_colors: usize,
) -> Result<AsepriteImport, String> {
    let file = decode(bytes)?;
    let (w, h) = (file.width, file.height);
    let n = file.frames.len();

    // Stack the frames vertically so quantization builds one shared palette.
    let mut sheet = RgbaImage::new(w, h * n as u32);
    for (i, frame) in file.frames.iter().enumerate() {
        image::imageops::replace(&mut sheet, &frame.image, 0, (i as u32 * h) as i64);
    }
    let result = super::import_dynamic_image(
        DynamicImage::ImageRgba8(sheet),
        name,
        max_colors,
        &super::ImportOptions::default(),
    )?;

    // Tokens are renamed by sorted color so output is stable across runs.
    let transparent = "{_}";
    let mut colors: Vec<&String> = result
        .palette
        .iter()
        .filter(|(token, _)| token.as_str() != transparent)
        .map(|(_, hex)| hex)
        .collect();
    colors.sort();
    colors.dedup();
    let token_of_hex: HashMap<&String, String> =
        colors.iter().enumerate().map(|(i, hex)| (*hex, format!("{{c{}}}", i + 1))).collect();
    let mut palette = serde_json::Map::new();
    for hex in &colors {
        palette.insert(token_of_hex[hex].clone(), serde_json::json!(hex));
    }
    let palette_name = format!("{}_palette", name);

    // Split each token's points by frame.
    let mut per_frame: Vec<BTreeMap<String, Vec<[u32; 2]>>> = vec![BTreeMap::new(); n];
    for (token, points) in &result.regions {
        if token == transparent {
            continue;
        }
        let new_token = &token_of_hex[&result.palette[token]];
        for &[x, y] in points {
            let frame = (y / h) as usize;
            per_frame[frame].entry(new_token.clone()).or_default().push([x, y % h]);
        }
    }

    let frame_name = |i: usize| if n == 1 { name.to_string() } else { format!("{}_{}", name, i) };
    let mut lines = vec![serde_json::json!({
        "type": "palette",
        "name": palette_name,
        "colors": palette,
    })];
    let mut uses_transparent = false;
    for (i, regions) in per_frame.iter_mut().enumerate() {
        let mut out = serde_json::Map::new();
        for (token, points) in regions.iter_mut() {
            points.sort_by_key(|[x, y]| (*y, *x));
            out.insert(token.clone(), serde_json::json!({ "points": points }));
        }
        if out.is_empty() {
            // A fully transparent frame still needs a region to be a valid sprite.
            out.insert(transparent.to_string(), serde_json::json!({ "points": [[0, 0]] }));
            uses_transparent = true;
        }
        lines.push(serde_json::json!({
            "type": "sprite",
            "name": frame_name(i),
            "size": [w, h],
            "palette": palette_name,
            "regions": out,
        }));
    }
    if uses_transparent {
        lines[0]["colors"][transparent] = serde_json::json!("#00000000");
    }
    if n > 1 {
        let durations: Vec<u32> = file.frames.iter().map(|f| f.duration_ms).collect();
        lines.push(animation(name, &(0..n).collect::<Vec<_>>(), &durations, &frame_name));
        for tag in &file.tags {
            lines.push(animation(
                &format!("{}_{}", name, tag.name),
                &tag.frame_order(),
                &durations,
                &frame_name,
            ));
        }
    }

    let jsonl = lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n") + "\n";
    Ok(AsepriteImport { jsonl, width: w, height: h, frames: n, colors: colors.len() })
}

fn animation(
    name: &str,
    order: &[usize],
    durations: &[u32],
    frame_name: &dyn Fn(usize) -> String,
) -> serde_json::Value {
    let frames: Vec<String> = order.iter().map(|&i| frame_name(i)).collect();
    let times: Vec<u32> = order.iter().map(|&i| durations[i]).collect();
    let mut anim = serde_json::json!({ "type": "animation", "name": name, "frames": frames });
    if times.windows(2).all(|p| p[0] == p[1]) {
        anim["duration"] = serde_json::json!(times[0]);
    } else {
        anim["frame_durations"] = serde_json::json!(times);
    }
    anim
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_over_opaque_and_transparent() {
        assert_eq!(over([1, 2, 3, 255], [9, 9, 9, 255]), [1, 2, 3, 255]);
        assert_eq!(over([1, 2, 3, 0], [9, 9, 9, 255]), [9, 9, 9, 255]);
        assert_eq!(over([255, 0, 0, 128], [0, 0, 0, 0]), [255, 0, 0, 128]);
        assert_eq!(over([255, 255, 255, 128], [0, 0, 0, 255]), [128, 128, 128, 255]);
        // Two half-transparent pixels: 128 + 128 - MUL_UN8(128, 128) = 192.
        assert_eq!(over([0, 0, 255, 128], [255, 0, 0, 128]), [85, 0, 170, 192]);
        assert_eq!(mul8(128, 128), 64);
        assert_eq!(scale_6bit(0), 0);
        assert_eq!(scale_6bit(63), 255);
        assert_eq!(scale_6bit(32), 130);
        assert_eq!(mul8(255, 77), 77);
    }

    #[test]
    fn test_tag_frame_order() {
        let tag = |d| AsepriteTag { name: "t".into(), from: 1, to: 4, direction: d };
        assert_eq!(tag(0).frame_order(), vec![1, 2, 3, 4]);
        assert_eq!(tag(1).frame_order(), vec![4, 3, 2, 1]);
        assert_eq!(tag(2).frame_order(), vec![1, 2, 3, 4, 3, 2]);
        assert_eq!(tag(3).frame_order(), vec![4, 3, 2, 1, 2, 3]);
        let two = AsepriteTag { name: "t".into(), from: 0, to: 1, direction: 2 };
        assert_eq!(two.frame_order(), vec![0, 1]);
    }

    #[test]
    fn test_is_aseprite() {
        assert!(is_aseprite(Path::new("a.aseprite"), b""));
        assert!(is_aseprite(Path::new("a.ASE"), b""));
        assert!(is_aseprite(Path::new("a.bin"), &[0, 0, 0, 0, 0xE0, 0xA5]));
        assert!(!is_aseprite(Path::new("a.png"), b"\x89PNG\r\n"));
    }

    #[test]
    fn test_decode_refuses_garbage_and_truncation() {
        assert!(decode(b"").unwrap_err().contains("truncated"));
        let mut header = vec![0u8; 128];
        assert!(decode(&header).unwrap_err().contains("magic"));
        header[4] = 0xE0;
        header[5] = 0xA5;
        header[6] = 1; // one frame
        header[8] = 4; // width
        header[10] = 4; // height
        header[12] = 32; // depth
        assert!(decode(&header).unwrap_err().contains("truncated"));
        header[12] = 24;
        assert!(decode(&header).unwrap_err().contains("color depth 24"));
    }

    #[test]
    fn test_decode_refuses_total_pixel_budget_before_allocating() {
        // 4096 frames of 4096x4096 would be 256 GiB of canvases; the header
        // alone must be refused.
        let mut header = vec![0u8; 128];
        header[4..6].copy_from_slice(&HEADER_MAGIC.to_le_bytes());
        header[6..8].copy_from_slice(&4096u16.to_le_bytes());
        header[8..10].copy_from_slice(&4096u16.to_le_bytes());
        header[10..12].copy_from_slice(&4096u16.to_le_bytes());
        header[12..14].copy_from_slice(&32u16.to_le_bytes());
        let err = decode(&header).unwrap_err();
        assert!(err.contains("too large to import"), "{err}");
        assert!(err.contains("4096 frames of 4096x4096"), "{err}");
    }

    #[test]
    fn test_decode_budget_does_not_wrap_at_2_pow_32() {
        // 4096x4096x256 is exactly 2^32 pixels, which wraps to 0 in a 32-bit
        // usize. The u64 budget must still refuse it.
        let mut header = vec![0u8; 128];
        header[4..6].copy_from_slice(&HEADER_MAGIC.to_le_bytes());
        header[6..8].copy_from_slice(&256u16.to_le_bytes());
        header[8..10].copy_from_slice(&4096u16.to_le_bytes());
        header[10..12].copy_from_slice(&4096u16.to_le_bytes());
        header[12..14].copy_from_slice(&32u16.to_le_bytes());
        let err = decode(&header).unwrap_err();
        assert!(err.contains("4294967296 pixels"), "{err}");
        assert_eq!(4096u64 * 4096 * 256, 1u64 << 32);
        assert_eq!((4096u32.wrapping_mul(4096)).wrapping_mul(256), 0);
    }

    #[test]
    fn test_resolve_link_follows_chains_and_refuses_cycles() {
        let cel = |frame: Option<usize>| Cel {
            layer: 0,
            x: 0,
            y: 0,
            opacity: 255,
            z: 0,
            data: match frame {
                Some(f) => CelData::Linked(f),
                None => CelData::Image { width: 1, height: 1, pixels: vec![7, 7, 7, 255] },
            },
        };
        let chain = vec![vec![cel(None)], vec![cel(Some(0))], vec![cel(Some(1))]];
        let data = resolve_link(&chain, &chain[2][0], 2).unwrap();
        assert!(matches!(data, CelData::Image { .. }));
        let cycle = vec![vec![cel(Some(1))], vec![cel(Some(0))]];
        let err = resolve_link(&cycle, &cycle[0][0], 0).unwrap_err();
        assert!(err.contains("cycle"), "{err}");
    }

    #[test]
    fn test_visibility_refuses_tilemap_and_blend() {
        let layer = |name: &str, kind, blend, flags| Layer {
            name: name.into(),
            flags,
            kind,
            child_level: 0,
            blend,
            opacity: 255,
        };
        let err = effective_visibility(&[layer("tiles", LAYER_TILEMAP, 0, 1)]).unwrap_err();
        assert!(err.contains("tilemap"), "{err}");
        let err = effective_visibility(&[layer("shade", LAYER_NORMAL, 1, 1)]).unwrap_err();
        assert!(err.contains("blend mode multiply"), "{err}");
        // Hidden layers are not refused and do not draw.
        assert_eq!(effective_visibility(&[layer("tiles", LAYER_TILEMAP, 0, 0)]).unwrap(), [false]);
        // A layer in a hidden group does not draw.
        let mut child = layer("child", LAYER_NORMAL, 0, 1);
        child.child_level = 1;
        let shown = effective_visibility(&[layer("g", LAYER_GROUP, 0, 0), child]).unwrap();
        assert_eq!(shown, [false, false]);
    }
}
