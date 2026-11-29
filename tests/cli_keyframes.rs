//! Keyframes must produce observable frames through the real CLI.
use image::AnimationDecoder;
use std::{fs::File, io::BufReader, process::Command};

const INPUT: &str = include_str!("fixtures/valid/css_keyframes.pxl");
fn run(text: &str, args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("keyframes.pxl");
    std::fs::write(&input, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(input)
        .args(args)
        .arg("-o")
        .arg(dir.path().join("out.png"))
        .output()
        .unwrap();
    (output, dir)
}
#[test]
fn spritesheet_samples_offsets_opacity_and_discrete_sprites() {
    let (result, dir) = run(INPUT, &["--spritesheet", "--animation", "move", "--fps", "4"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    // Four samples at 0, .25, .5, .75: the terminal keyframe is a boundary,
    // not an extra frame that lengthens playback.
    assert_eq!(sheet.dimensions(), (32, 8));
    assert_eq!(sheet.get_pixel(1, 1).0, [255, 0, 0, 255]);
    assert_eq!(sheet.get_pixel(8 + 2, 1).0, [255, 0, 0, 191]);
    assert_eq!(sheet.get_pixel(16 + 3, 1).0, [0, 0, 255, 128]);
    assert_eq!(sheet.get_pixel(24 + 4, 1).0, [0, 0, 255, 64]);
}
#[test]
fn gif_uses_total_animation_duration() {
    let (result, dir) = run(INPUT, &["--gif", "--animation", "move", "--fps", "4"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let frames = image::codecs::gif::GifDecoder::new(BufReader::new(
        File::open(dir.path().join("out.png")).unwrap(),
    ))
    .unwrap()
    .into_frames()
    .collect_frames()
    .unwrap();
    assert_eq!(frames.len(), 4);
    assert_eq!(
        frames
            .iter()
            .map(|f| {
                let (n, d) = f.delay().numer_denom_ms();
                n / d
            })
            .sum::<u32>(),
        1000
    );
}
#[test]
fn invalid_keyframe_is_named_in_render_error() {
    let (result, _) = run(
        &INPUT.replace("offset:[4,0]", "transform:'unknown(2)'"),
        &["--gif", "--animation", "move"],
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("unknown"));
}

fn animation(keyframes: &str, extra: &str) -> String {
    format!(
        "{}{{type:'animation',name:'move',duration:'1s',keyframes:{{{keyframes}}}{extra}}}\n",
        INPUT.split("{type:\"animation\"").next().unwrap()
    )
}
#[test]
fn transform_rotation_is_sampled_between_endpoints() {
    let text = animation(
        "from:{sprite:'red',transform:'rotate(0deg)'},to:{transform:'rotate(180deg)'}",
        "",
    );
    let (result, dir) = run(&text, &["--spritesheet", "--fps", "4"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    // At t=.5 rotate 90 degrees about the sprite center, without canvas resizing.
    assert_eq!(sheet.get_pixel(16 + 6, 1).0, [255, 0, 0, 255]);
    assert_eq!(sheet.get_pixel(16 + 1, 1).0, [0, 0, 0, 0]);
}
#[test]
fn easing_and_sparse_property_tracks_change_pixels() {
    let keys = "from:{sprite:'red',offset:[0,0]},'50%':{sprite:'blue'},to:{offset:[4,0]}";
    for (timing, position) in
        [("linear", 2), ("ease-in", 1), ("steps(2, jump-end)", 1), ("cubic-bezier(0,0,1,1)", 2)]
    {
        let text = animation(keys, &format!(",timing_function:'{timing}'"));
        let (result, dir) = run(&text, &["--spritesheet", "--fps", "4"]);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
        assert_eq!(sheet.get_pixel(8 + position, 1).0, [255, 0, 0, 255], "{timing}");
    }
}
#[test]
fn output_scale_scales_motion_as_well_as_sprite() {
    let (result, dir) = run(INPUT, &["--spritesheet", "--fps", "4", "--scale", "2"]);
    assert!(result.status.success());
    let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    assert_eq!(sheet.dimensions(), (64, 16));
    assert_eq!(sheet.get_pixel(32 + 6, 2).0, [0, 0, 255, 128]);
}
#[test]
fn invalid_timeline_is_diagnosed_by_validate_and_render() {
    for (keys, diagnostic) in [
        ("from:{sprite:'red'},'150%':{opacity:0}", "position"),
        ("from:{sprite:'red'},'0%':{sprite:'blue'}", "duplicate"),
        ("from:{sprite:'red'},to:{opacity:2}", "opacity"),
        ("from:{sprite:'red'},to:{transform:'bad(1)'}", "unknown"),
    ] {
        let text = animation(keys, "");
        let (result, dir) = run(&text, &["--gif"]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("validate")
            .arg(dir.path().join("keyframes.pxl"))
            .output()
            .unwrap();
        let messages = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(messages.contains(diagnostic), "{messages}");
    }
}
#[test]
fn invalid_sampling_rate_and_missing_sprite_fail_explicitly() {
    for fps in ["0", "101"] {
        let (result, _) = run(INPUT, &["--gif", "--fps", fps]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("fps"));
    }
    let (result, _) = run(&INPUT.replace("sprite:\"blue\"", "sprite:\"missing\""), &["--gif"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing"));
}

#[test]
fn library_animation_validation_accepts_keyframes_and_checks_references() {
    let parsed = pixelsrc::parse_stream(std::io::Cursor::new(INPUT));
    let mut sprites = Vec::new();
    let mut animation = None;
    for object in parsed.objects {
        match object {
            pixelsrc::TtpObject::Sprite(sprite) => sprites.push(sprite),
            pixelsrc::TtpObject::Animation(anim) => animation = Some(anim),
            _ => {}
        }
    }
    let mut animation = animation.unwrap();
    assert!(pixelsrc::animation::validate_animation(&animation, &sprites).is_empty());
    sprites.retain(|sprite| sprite.name != "blue");
    assert!(pixelsrc::animation::validate_animation(&animation, &sprites)
        .iter()
        .any(|warning| warning.message.contains("blue")));
    animation.timing_function = Some("cubic-bezier(0,NaN,1,1)".into());
    assert!(pixelsrc::animation::validate_animation(&animation, &sprites)
        .iter()
        .any(|warning| warning.message.contains("finite")));
}

#[test]
fn positive_scale_endpoint_renders_interpolated_pixels() {
    let text = animation("from:{sprite:'red'},to:{transform:'scale(2)'}", "");
    let (result, dir) = run(&text, &["--spritesheet", "--fps", "4"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    assert_eq!(sheet.get_pixel(1, 1).0, [255, 0, 0, 255]);
    assert_eq!(sheet.get_pixel(16, 0).0, [255, 0, 0, 255]);
}
#[test]
fn endpoint_only_nonpositive_and_oversize_scales_have_diagnostics() {
    for transform in ["scale(0)", "scale(0,1)", "scale(-1)", "scaleX(0)", "scaleY(-1)", "scale(65)"]
    {
        let text = animation(&format!("from:{{sprite:'red'}},to:{{transform:'{transform}'}}"), "");
        let (result, dir) = run(&text, &["--gif"]);
        assert!(!result.status.success(), "accepted endpoint {transform}");
        let messages = String::from_utf8_lossy(&result.stderr);
        assert!(messages.contains("scale"), "{messages}");
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("validate")
            .arg(dir.path().join("keyframes.pxl"))
            .output()
            .unwrap();
        let messages = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(messages.contains("scale"), "{transform}: {messages}");
    }
}
