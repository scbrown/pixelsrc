//! Decode animations to verify container timing, alpha, and repeat metadata.
use image::{AnimationDecoder, Rgba, RgbaImage};
use pixelsrc::animated_output::{encode, AnimationFormat};
use std::io::Cursor;
use std::process::Command;

const SOURCE: &str = r##"{type:"palette",name:"p",colors:{x:"#ff000080"}}
{type:"sprite",name:"a",size:[1,1],palette:"p",regions:{x:{rect:[0,0,1,1]}}}
{type:"sprite",name:"b",size:[1,1],palette:"p",regions:{x:{rect:[0,0,1,1]}}}
{type:"animation",name:"timing",frames:["a","b"],frame_durations:[15,45],loop:false}
"##;

fn check(bytes: &[u8], format: AnimationFormat, loops: bool) {
    let frames = match format {
        AnimationFormat::Apng => {
            let decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).unwrap();
            let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
            assert_eq!(
                reader.info().animation_control.unwrap().num_plays,
                if loops { 0 } else { 1 }
            );
            let mut buf = vec![0; reader.output_buffer_size()];
            reader.next_frame(&mut buf).unwrap();
            decoder.apng().into_frames().collect_frames().unwrap()
        }
        AnimationFormat::Webp => {
            // ANIM's loop count is not exposed by image's decoder.
            let anim = bytes.windows(4).position(|s| s == b"ANIM").unwrap();
            assert_eq!(
                u16::from_le_bytes([bytes[anim + 12], bytes[anim + 13]]),
                if loops { 0 } else { 1 }
            );
            image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
                .unwrap()
                .into_frames()
                .collect_frames()
                .unwrap()
        }
        AnimationFormat::Gif => unreachable!(),
    };
    assert_eq!(frames.len(), 2);
    for (frame, ms) in frames.iter().zip([15, 45]) {
        let (n, d) = frame.delay().numer_denom_ms();
        assert_eq!(n / d, ms);
        assert_eq!(frame.buffer().get_pixel(0, 0).0, [255, 0, 0, 128]);
    }
}

#[test]
fn lossless_containers_round_trip_timing_alpha_and_loops() {
    let frames = vec![RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128])); 2];
    for format in [AnimationFormat::Apng, AnimationFormat::Webp] {
        for loops in [false, true] {
            check(&encode(&frames, &[15, 45], loops, format).unwrap(), format, loops);
        }
    }
}

#[test]
fn cli_accepts_millisecond_delays_only_for_lossless_containers() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.pxl");
    std::fs::write(&input, SOURCE).unwrap();
    for (flag, format) in [("--apng", AnimationFormat::Apng), ("--webp", AnimationFormat::Webp)] {
        let output = dir.path().join("animation");
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .args(["render", flag, "--animation", "timing"])
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        check(&std::fs::read(output).unwrap(), format, false);
    }
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["render", "--gif"])
        .arg(&input)
        .arg("-o")
        .arg(dir.path().join("bad.gif"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("10 ms"));
}

#[test]
fn animation_flags_conflict() {
    for flags in [["--gif", "--apng"], ["--gif", "--webp"], ["--apng", "--webp"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .args(["render", "unused.pxl"])
            .args(flags)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("cannot be used with"));
    }
}

#[test]
fn source_api_round_trips() {
    for format in [AnimationFormat::Apng, AnimationFormat::Webp] {
        check(
            &pixelsrc::animated_output::render_source(SOURCE, "timing", format, 1).unwrap(),
            format,
            false,
        );
    }
}

#[cfg(feature = "wasm")]
#[test]
fn wasm_animation_calls() {
    check(&pixelsrc::wasm::render_to_apng(SOURCE, "timing"), AnimationFormat::Apng, false);
    check(&pixelsrc::wasm::render_to_webp(SOURCE, "timing"), AnimationFormat::Webp, false);
}

#[test]
fn invalid_frames_and_delays_fail() {
    for format in [AnimationFormat::Apng, AnimationFormat::Webp] {
        assert!(encode(&[], &[], true, format).is_err());
        let frames = vec![RgbaImage::new(1, 1)];
        assert!(encode(&frames, &[], true, format).is_err());
        assert!(encode(&frames, &[0], true, format).is_err());
        assert!(
            encode(&[RgbaImage::new(1, 1), RgbaImage::new(2, 1)], &[15, 15], true, format).is_err()
        );
    }
}

#[test]
fn project_previews_write_selected_containers() {
    for (container, format, extension) in
        [("apng", AnimationFormat::Apng, "png"), ("webp", AnimationFormat::Webp, "webp")]
    {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/pxl/animations")).unwrap();
        std::fs::write(dir.path().join("src/pxl/animations/timing.pxl"), SOURCE).unwrap();
        std::fs::write(
            dir.path().join("pxl.toml"),
            format!(
                r#"
[project]
name = "preview-test"
src = "src/pxl"
out = "build"
[animations]
sources = ["animations/*.pxl"]
preview = true
preview_format = "{container}"
"#
            ),
        )
        .unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("build")
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        check(
            &std::fs::read(dir.path().join(format!("build/animations/timing.{extension}")))
                .unwrap(),
            format,
            false,
        );
    }
}
