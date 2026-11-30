use std::process::Command;

#[test]
fn grid_sprites_can_exceed_cells_but_warn_when_clipped() {
    let dir = tempfile::tempdir().unwrap();
    for (row, clipped) in [(".B..", false), ("...B", true)] {
        let input = dir.path().join("scene.pxl");
        std::fs::write(&input, format!(r##"
{{type:"palette",name:"p",colors:{{gold:"#ffc914"}}}}
{{type:"sprite",name:"big",size:[16,16],palette:"p",regions:{{gold:{{rect:[0,0,16,16]}}}}}}
{{type:"composition",name:"scene",size:[32,32],cell_size:[8,8],sprites:{{".":null,B:"big"}},layers:[{{map:["....","{row}","....","...."]}}]}}
"##)).unwrap();
        for strict in [false, true] {
            let output = dir.path().join("scene.png");
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_pxl"));
            cmd.arg("render").arg(&input).args(["-c", "scene", "-o"]).arg(&output);
            if strict {
                cmd.arg("--strict");
            }
            let result = cmd.output().unwrap();
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert_eq!(result.status.success(), !(strict && clipped), "{stderr}");
            assert!(!stderr.contains("exceeds cell size"), "{stderr}");
            assert_eq!(stderr.contains("clipped"), clipped, "{stderr}");
            if result.status.success() {
                let image = image::open(&output).unwrap().to_rgba8();
                assert_eq!(image.dimensions(), (32, 32));
                assert_eq!(
                    image.get_pixel(if clipped { 31 } else { 23 }, 23).0,
                    [255, 201, 20, 255]
                );
            }
        }
    }
}

#[test]
fn positioned_and_nested_clipping_share_bounds_checks() {
    use pixelsrc::composition::{render_composition, render_composition_nested, RenderContext};
    use pixelsrc::models::Composition;
    use pixelsrc::registry::CompositionRegistry;
    use std::collections::HashMap;
    let sprites = HashMap::from([(
        "dot".to_string(),
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])),
    )]);
    for (x, y, clipped) in [
        (0, 0, false),
        (2, 2, false),
        (-1, 0, true),
        (0, -1, true),
        (3, 0, true),
        (0, 3, true),
        (4, 4, true),
    ] {
        let comp: Composition = serde_json::from_value(serde_json::json!({
            "name":"scene", "size":[4,4], "layers":[{"sprite":"dot","x":x,"y":y}]
        }))
        .unwrap();
        for nested in [false, true] {
            for strict in [false, true] {
                let result = if nested {
                    render_composition_nested(
                        &comp,
                        &sprites,
                        Some(&CompositionRegistry::new()),
                        &mut RenderContext::new(),
                        strict,
                        None,
                    )
                } else {
                    render_composition(&comp, &sprites, strict, None)
                };
                assert_eq!(result.is_err(), strict && clipped);
                if let Ok((image, warnings)) = result {
                    assert_eq!(image.dimensions(), (4, 4));
                    assert_eq!(warnings.len(), usize::from(clipped));
                }
            }
        }
    }
}
