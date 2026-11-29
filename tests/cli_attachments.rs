//! Attachments must affect real CLI output, or name unsupported behavior.
use std::process::Command;
const INPUT: &str = r##"{type:'palette',name:'p',colors:{r:'#ff0000',b:'#0000ff',g:'#00ff00'}}
{type:'sprite',name:'a',size:[8,8],palette:'p',regions:{r:{rect:[1,1,1,1]}}}
{type:'sprite',name:'b',size:[8,8],palette:'p',regions:{r:{rect:[3,1,1,1]}}}
{type:'sprite',name:'tail',size:[1,1],palette:'p',regions:{b:{rect:[0,0,1,1]}}}
{type:'sprite',name:'tip',size:[1,2],palette:'p',regions:{g:{rect:[0,1,1,1]}}}
{type:'animation',name:'att',frames:['a','b'],duration:100,attachments:[{name:'tail',anchor:[1,3],chain:['tail','tip'],delay:1 EXTRA}]}
"##;
fn render(text: &str, args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.pxl");
    std::fs::write(&input, text).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(input)
        .args(args)
        .arg("-o")
        .arg(dir.path().join("out.png"))
        .output()
        .unwrap();
    (result, dir)
}
fn sheet(text: &str, args: &[&str]) -> image::RgbaImage {
    let (result, dir) = render(text, args);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    image::open(dir.path().join("out.png")).unwrap().to_rgba8()
}
#[test]
fn position_chain_follows_parent_with_per_segment_delay() {
    let image = sheet(&INPUT.replace(" EXTRA", ""), &["--spritesheet"]);
    assert_eq!(image.get_pixel(1, 3).0, [0, 0, 255, 255]);
    assert_eq!(image.get_pixel(8 + 3, 3).0, [0, 0, 255, 255]);
    assert_eq!(image.get_pixel(8 + 1, 4).0, [0, 255, 0, 255]);
    assert_eq!(image.get_pixel(8 + 3, 1).0, [255, 0, 0, 255]);
}
#[test]
fn explicit_keyframes_interpolate_without_parent_motion() {
    let text = INPUT
        .replace("['a','b']", "['a','a']")
        .replace(" EXTRA", ",keyframes:{'0':{offset:[0,0]},'2':{offset:[4,0]}}");
    let image = sheet(&text, &["--spritesheet"]);
    assert_eq!(image.get_pixel(8 + 3, 3).0, [0, 0, 255, 255]);
    assert_eq!(image.get_pixel(8 + 1, 4).0, [0, 255, 0, 255]);
}
#[test]
fn attachment_depth_and_output_scale_are_observable() {
    for (depth, expected) in [(-1, [255, 0, 0, 255]), (1, [0, 0, 255, 255])] {
        let text = INPUT
            .replace("[1,3]", "[1,1]")
            .replace("['tail','tip']", "['tail']")
            .replace(" EXTRA", &format!(",z_index:{depth}"));
        let image = sheet(&text, &["--spritesheet", "--scale", "2"]);
        assert_eq!(image.get_pixel(2, 2).0, expected);
    }
}
#[test]
fn missing_chain_sprite_is_not_replaced_silently() {
    let text = INPUT.replace(" EXTRA", "").replace("['tail','tip']", "['missing']");
    let (result, _) = render(&text, &["--gif"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing"));
}
#[test]
fn unsupported_physics_and_invalid_keys_are_diagnosed() {
    for (extra, message) in [
        (",follow:'velocity'", "position"),
        (",follow:'rotation'", "position"),
        (",damping:0.8", "damping"),
        (",stiffness:0.5", "stiffness"),
        (",keyframes:{'bad':{offset:[0,0]}}", "indices"),
    ] {
        let (result, dir) = render(&INPUT.replace(" EXTRA", extra), &["--gif"]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(message));
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("validate")
            .arg(dir.path().join("in.pxl"))
            .output()
            .unwrap();
        let messages = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(messages.contains(message), "{messages}");
    }
}
#[test]
fn css_parent_frames_also_receive_attachments() {
    let text = INPUT
        .replace(
            "frames:['a','b'],duration:100",
            "keyframes:{from:{sprite:'a',offset:[0,0]},to:{offset:[4,0]}},duration:'1s'",
        )
        .replace(" EXTRA", "");
    let image = sheet(&text, &["--spritesheet", "--fps", "4"]);
    assert_eq!(image.dimensions(), (32, 8));
    assert_eq!(image.get_pixel(16 + 3, 3).0, [0, 0, 255, 255]);
    assert_eq!(image.get_pixel(16 + 2, 4).0, [0, 255, 0, 255]);
}
