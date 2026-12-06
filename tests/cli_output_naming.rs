use std::process::Command;

#[test]
fn selected_sprite_uses_exact_filename_despite_unselected_compositions() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("scene.pxl");
    std::fs::write(
        &input,
        r##"{type:"palette",name:"p",colors:{x:"#ff0000"}}
{type:"sprite",name:"dot",size:[1,1],palette:"p",regions:{x:{rect:[0,0,1,1]}}}
{type:"composition",name:"scene",size:[1,1],layers:[{sprite:"dot"}]}
"##,
    )
    .unwrap();
    for selected in [true, false] {
        let output_dir = dir.path().join(if selected { "selected" } else { "all" });
        std::fs::create_dir(&output_dir).unwrap();
        let output = output_dir.join("dot.png");
        let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
        command.arg("render").arg(&input).arg("--no-project");
        if selected {
            command.args(["-s", "dot"]);
        }
        let result = command.arg("-o").arg(&output).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(output.exists(), selected);
        assert_eq!(output_dir.join("dot_dot.png").exists(), !selected);
        assert_eq!(output_dir.join("dot_scene.png").exists(), !selected);
        let sprite_output = if selected { output } else { output_dir.join("dot_dot.png") };
        assert_eq!(
            image::open(sprite_output).unwrap().to_rgba8().get_pixel(0, 0).0,
            [255, 0, 0, 255]
        );
    }
}
