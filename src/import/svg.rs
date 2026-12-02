//! SVG geometry import with explicit diagnostics for unsupported content.
use std::path::Path;

use kurbo::{Affine, Point};
use roxmltree::Node;
use serde_json::{json, Map, Value};

/// Imported JSONL and ordered element diagnostics.
pub struct SvgImport {
    /// Palette and sprite definitions.
    pub jsonl: String,
    /// One diagnostic for every unsupported element.
    pub skipped: Vec<String>,
}

/// Detect SVG by extension or its root element, including XML declarations.
pub fn is_svg(path: &Path, bytes: &[u8]) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        || std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| roxmltree::Document::parse(s).ok())
            .is_some_and(|d| d.root_element().tag_name().name() == "svg")
}

fn numbers(text: &str) -> Result<Vec<f64>, String> {
    let pattern = regex::Regex::new(r"[-+]?(?:\d*\.\d+|\d+\.?\d*)(?:[eE][-+]?\d+)?")
        .expect("constant number regex");
    let mut end = 0;
    let mut values = Vec::new();
    for m in pattern.find_iter(text) {
        if !text[end..m.start()].chars().all(|c| c.is_whitespace() || c == ',') {
            return Err("invalid numeric list".into());
        }
        let value: f64 = m.as_str().parse().map_err(|_| "invalid number")?;
        if !value.is_finite() {
            return Err("non-finite number".into());
        }
        values.push(value);
        end = m.end();
    }
    if !text[end..].trim().is_empty() {
        return Err("unsupported units or numeric syntax".into());
    }
    Ok(values)
}

fn transform(mut text: &str) -> Result<Affine, String> {
    let mut result = Affine::IDENTITY;
    while !text.trim().is_empty() {
        text = text.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        let (name, rest) = text.split_once('(').ok_or("invalid transform")?;
        let (args, tail) = rest.split_once(')').ok_or("invalid transform")?;
        let v = numbers(args)?;
        let next = match (name.trim(), v.as_slice()) {
            ("translate", [x]) => Affine::translate((*x, 0.0)),
            ("translate", [x, y]) => Affine::translate((*x, *y)),
            ("scale", [x]) => Affine::scale(*x),
            ("scale", [x, y]) => Affine::scale_non_uniform(*x, *y),
            ("rotate", [a]) => Affine::rotate(a.to_radians()),
            ("rotate", [a, x, y]) => {
                Affine::translate((*x, *y))
                    * Affine::rotate(a.to_radians())
                    * Affine::translate((-*x, -*y))
            }
            ("matrix", [a, b, c, d, e, f]) => Affine::new([*a, *b, *c, *d, *e, *f]),
            _ => return Err(format!("unsupported transform {}", name.trim())),
        };
        result *= next;
        text = tail;
    }
    Ok(result)
}

fn property<'a>(node: Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.attribute("style")
        .and_then(|style| {
            style
                .split(';')
                .filter_map(|p| p.split_once(':'))
                .filter(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
                .next_back()
        })
        .or_else(|| node.attribute(key))
}

fn inherited<'a>(node: Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.ancestors().filter(|n| n.is_element()).find_map(|n| property(n, key))
}

fn coordinate(node: Node<'_, '_>, key: &str, default: f64) -> Result<f64, String> {
    let Some(text) = node.attribute(key) else {
        return Ok(default);
    };
    let values = numbers(text.strip_suffix("px").unwrap_or(text))?;
    match values.as_slice() {
        [v] => Ok(*v),
        _ => Err(format!("invalid {key}")),
    }
}

fn snap(v: f64) -> f64 {
    v.round()
}
fn point(t: Affine, x: f64, y: f64) -> [f64; 2] {
    let p = t * Point::new(x, y);
    [snap(p.x), snap(p.y)]
}

fn path_shape(paths: Vec<crate::path::Subpath>, t: Affine, stroke: bool) -> Value {
    let mut text = String::new();
    for path in paths {
        for (i, p) in path.vertices.iter().enumerate() {
            let [x, y] = point(t, f64::from(p[0]), f64::from(p[1]));
            text.push_str(&format!("{} {x} {y} ", if i == 0 { "M" } else { "L" }));
        }
        if !stroke {
            text.push_str("Z ");
        }
        // Close stroked contours explicitly without filling their interiors.
        if path.closed && stroke {
            if let Some(p) = path.vertices.first() {
                let [x, y] = point(t, f64::from(p[0]), f64::from(p[1]));
                text.push_str(&format!("L {x} {y} "));
            }
        }
    }
    json!({"path":text})
}

fn geometry(n: Node<'_, '_>, t: Affine, stroke: bool) -> Result<Value, String> {
    let tag = n.tag_name().name();
    let x = coordinate(n, "x", 0.0)?;
    let y = coordinate(n, "y", 0.0)?;
    let c = t.as_coeffs();
    let axis = c[1].abs() < 1e-9 && c[2].abs() < 1e-9 && c[0] > 0.0 && c[3] > 0.0;
    let mut shape = match tag {
        "rect" => {
            let w = coordinate(n, "width", 0.0)?;
            let h = coordinate(n, "height", 0.0)?;
            if w <= 0.0 || h <= 0.0 {
                return Err("empty rectangle".into());
            }
            if axis && point(t, x, y).iter().all(|v| *v >= 0.0) {
                let [x, y] = point(t, x, y);
                if stroke {
                    json!({"stroke":[x as i64,y as i64,snap(w*c[0]) as i64,snap(h*c[3]) as i64]})
                } else {
                    let mut shape = json!({"rect":{"x":x as i64,"y":y as i64,"width":snap(w*c[0]) as i64,"height":snap(h*c[3]) as i64}});
                    if n.has_attribute("rx") {
                        shape["rect"]["rx"] = json!(snap(coordinate(n, "rx", 0.0)? * c[0]) as u32);
                    }
                    shape
                }
            } else {
                let d = format!("M{x} {y} h{w} v{h} h{} Z", -w);
                path_shape(crate::path::parse_subpaths(&d).map_err(|e| e.to_string())?, t, stroke)
            }
        }
        "circle" | "ellipse" => {
            let cx = coordinate(n, "cx", 0.0)?;
            let cy = coordinate(n, "cy", 0.0)?;
            let rx = coordinate(n, if tag == "circle" { "r" } else { "rx" }, 0.0)?;
            let ry = if tag == "circle" { rx } else { coordinate(n, "ry", 0.0)? };
            if rx <= 0.0 || ry <= 0.0 {
                return Err("empty ellipse".into());
            }
            if axis && !stroke {
                let [cx, cy] = point(t, cx, cy);
                let rx = snap(rx * c[0]) as i64;
                let ry = snap(ry * c[3]) as i64;
                if tag == "circle" && rx == ry {
                    json!({"circle":{"cx":cx as i64,"cy":cy as i64,"r":rx}})
                } else {
                    json!({"ellipse":{"cx":cx as i64,"cy":cy as i64,"rx":rx,"ry":ry}})
                }
            } else {
                let d = format!(
                    "M{} {cy} A{rx} {ry} 0 1 0 {} {cy} A{rx} {ry} 0 1 0 {} {cy} Z",
                    cx + rx,
                    cx - rx,
                    cx + rx
                );
                path_shape(crate::path::parse_subpaths(&d).map_err(|e| e.to_string())?, t, stroke)
            }
        }
        "polygon" | "polyline" | "line" => {
            let points = if tag == "line" {
                vec![
                    coordinate(n, "x1", 0.0)?,
                    coordinate(n, "y1", 0.0)?,
                    coordinate(n, "x2", 0.0)?,
                    coordinate(n, "y2", 0.0)?,
                ]
            } else {
                numbers(n.attribute("points").ok_or("missing points")?)?
            };
            if points.len() < 4 || points.len() % 2 != 0 {
                return Err("invalid points".into());
            }
            let vertices: Vec<_> =
                points.as_chunks::<2>().0.iter().map(|p| point(t, p[0], p[1])).collect();
            if vertices.iter().flatten().any(|v| *v < 0.0) {
                let path = crate::path::Subpath {
                    vertices: points
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| [p[0] as f32, p[1] as f32])
                        .collect(),
                    closed: tag == "polygon",
                };
                return Ok(path_shape(vec![path], t, stroke || tag != "polygon"));
            }
            let vertices: Vec<[u32; 2]> =
                vertices.iter().map(|p| [p[0] as u32, p[1] as u32]).collect();
            if tag == "polygon" && !stroke {
                let text = vertices
                    .iter()
                    .map(|p| format!("{},{}", p[0], p[1]))
                    .collect::<Vec<_>>()
                    .join(" ");
                json!({"polygon":text})
            } else {
                let mut vertices = vertices;
                if tag == "polygon" {
                    vertices.push(vertices[0]);
                }
                if tag == "line" {
                    json!({"line":vertices})
                } else {
                    json!({"polyline":vertices})
                }
            }
        }
        "path" => path_shape(
            crate::path::parse_subpaths(n.attribute("d").ok_or("missing d")?)
                .map_err(|e| e.to_string())?,
            t,
            stroke,
        ),
        _ => return Err("unsupported element".into()),
    };
    if stroke || tag == "polyline" || tag == "line" {
        let width = inherited(n, "stroke-width").map(numbers).transpose()?.unwrap_or(vec![1.0]);
        let width = *width.first().ok_or("invalid stroke-width")?;
        shape["stroke-width"] = json!((width * c[0].hypot(c[1])).round().max(1.0) as u32);
    }
    if let Some(rule) = inherited(n, "fill-rule") {
        shape["fill-rule"] = json!(rule);
    }
    Ok(shape)
}

/// Import SVG elements, scale to a pixel grid, and report unsupported elements.
///
/// # Errors
/// Returns an error for malformed XML, invalid viewport or output dimensions.
pub fn import_svg(source: &str, name: &str, size: Option<&str>) -> Result<SvgImport, String> {
    let doc = roxmltree::Document::parse(source).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err("root element must be svg".into());
    }
    let viewport = if let Some(v) = root.attribute("viewBox") {
        numbers(v)?
    } else {
        vec![0.0, 0.0, coordinate(root, "width", 0.0)?, coordinate(root, "height", 0.0)?]
    };
    let [x, y, w, h] = viewport.as_slice() else {
        return Err("viewBox needs four numbers".into());
    };
    if *w <= 0.0 || *h <= 0.0 {
        return Err("SVG needs a positive viewBox or width/height".into());
    }
    let (width, height) = if let Some(size) = size {
        let (a, b) = size.split_once('x').ok_or("--size must be WxH")?;
        (
            a.parse::<u32>().map_err(|_| "invalid width")?,
            b.parse::<u32>().map_err(|_| "invalid height")?,
        )
    } else {
        (w.round() as u32, h.round() as u32)
    };
    if width == 0 || height == 0 {
        return Err("--size dimensions must be positive".into());
    }
    let base = Affine::scale_non_uniform(f64::from(width) / w, f64::from(height) / h)
        * Affine::translate((-x, -y));
    let mut skipped = Vec::new();
    let mut colors = Map::new();
    let mut color_tokens: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut painted: Vec<(String, Value)> = Vec::new();
    for node in root.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        if matches!(tag, "svg" | "g" | "defs") {
            if let Err(reason) = transform(node.attribute("transform").unwrap_or("")) {
                let id = node.attribute("id").map(|id| format!(" id=\"{id}\"")).unwrap_or_default();
                skipped.push(format!("Skipped <{tag}{id}>: {reason}"));
            }
            continue;
        }
        let label = node
            .attribute("id")
            .map(|id| format!("<{tag} id=\"{id}\">"))
            .unwrap_or_else(|| format!("<{tag}>"));
        let result = (|| {
            if node
                .ancestors()
                .skip(1)
                .any(|n| n.is_element() && !matches!(n.tag_name().name(), "svg" | "g"))
            {
                return Err("unsupported container".into());
            }
            let mut t = base;
            let ancestors: Vec<_> = node.ancestors().filter(|n| n.is_element()).collect();
            for n in ancestors.iter().rev() {
                t *= transform(n.attribute("transform").unwrap_or(""))?;
                for key in ["filter", "mask", "clip-path"] {
                    if property(*n, key).is_some_and(|v| v != "none") {
                        return Err(format!("unsupported {key}"));
                    }
                }
            }
            let fill = inherited(node, "fill").unwrap_or("black");
            let stroke = fill == "none" || matches!(tag, "line" | "polyline");
            let paint = if stroke {
                inherited(node, "stroke").filter(|v| *v != "none").ok_or("no supported paint")?
            } else {
                fill
            };
            let rgba = crate::color::parse_color(paint).map_err(|e| e.to_string())?;
            let shape = geometry(node, t, stroke)?;
            let color = format!("#{:02x}{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2], rgba[3]);
            let token = if let Some(token) = color_tokens.get(&color) {
                token.clone()
            } else {
                let preferred = node
                    .attribute("id")
                    .or_else(|| node.attribute("class").and_then(|v| v.split_whitespace().next()))
                    .unwrap_or("color");
                let preferred: String = preferred
                    .chars()
                    .map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                    .collect();
                let mut token = preferred.clone();
                let mut i = 2;
                while colors.contains_key(&token) {
                    token = format!("{preferred}_{i}");
                    i += 1;
                }
                colors.insert(token.clone(), json!(color));
                color_tokens.insert(color, token.clone());
                token
            };
            painted.push((token, shape));
            Ok::<_, String>(())
        })();
        if let Err(reason) = result {
            skipped.push(format!("Skipped {label}: {reason}"));
        }
    }
    let mut pieces: Map<String, Value> = Map::new();
    for (i, (token, shape)) in painted.iter().enumerate() {
        let later: Vec<_> = painted[i + 1..]
            .iter()
            .filter(|(other, _)| other != token)
            .map(|(_, s)| s.clone())
            .collect();
        let piece =
            if later.is_empty() { shape.clone() } else { json!({"base":shape,"subtract":later}) };
        pieces.entry(token.clone()).or_insert_with(|| json!({"union":[],"z":i}))["union"]
            .as_array_mut()
            .expect("union array")
            .push(piece);
    }
    let palette = json!({"type":"palette","name":format!("{name}_palette"),"colors":colors});
    let sprite = json!({"type":"sprite","name":name,"size":[width,height],"palette":format!("{name}_palette"),"regions":pieces});
    Ok(SvgImport { jsonl: format!("{palette}\n{sprite}\n"), skipped })
}
