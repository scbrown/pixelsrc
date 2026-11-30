use pixelsrc::shapes::{rasterize_arc, rasterize_ellipse, rasterize_ring};
use std::collections::HashSet;
use std::process::Command;

#[test]
fn rings_match_circle_rounding_and_quarters_partition_them() {
    for outer in 2..10 {
        for inner in 1..outer {
            let ring = rasterize_ring(12, 12, outer, inner);
            let outer_disk = rasterize_ellipse(12, 12, outer, outer);
            let hole = rasterize_ellipse(12, 12, inner, inner);
            assert_eq!(ring, outer_disk.difference(&hole).copied().collect());
            assert_eq!(
                ring.iter().filter(|&&(x, y)| y == 12 && x > 12).count(),
                (outer - inner) as usize
            );
            let mut union = HashSet::new();
            for quarter in 0..4 {
                let arc = rasterize_arc(
                    12,
                    12,
                    outer,
                    inner,
                    f64::from(quarter * 90),
                    f64::from((quarter + 1) * 90),
                );
                assert!(union.is_disjoint(&arc));
                union.extend(arc);
            }
            assert_eq!(ring, union);
        }
    }
}
#[test]
fn arcs_wrap_and_full_sweeps_match_rings_and_zero_inner_is_a_pie() {
    let ring = rasterize_ring(10, 10, 6, 3);
    assert_eq!(ring, rasterize_arc(10, 10, 6, 3, 10.0, 370.0));
    assert_eq!(rasterize_arc(10, 10, 6, 3, 270.0, 90.0), rasterize_arc(10, 10, 6, 3, -90.0, 90.0));
    assert!(rasterize_arc(10, 10, 6, 3, 20.0, 20.0).is_empty());
    let pie = rasterize_arc(10, 10, 6, 0, 0.0, 90.0);
    assert!(pie.contains(&(10, 10)));
    assert!(pie.contains(&(15, 11)));
    assert!(!pie.contains(&(9, 11)));
}
#[test]
fn cli_renders_translucent_ring_and_arc_without_overpainting_holes() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("ring.pxl");
    std::fs::write(&input,r##"{type:'sprite',name:'ring',size:[17,17],palette:{a:'#ff000080',b:'#00ff0080'},regions:{a:{ring:[8,8,7,5]},b:{arc:[8,8,4,2,0,90]}}}"##).unwrap();
    let out = dir.path().join("ring.png");
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(input)
        .args(["--strict", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let image = image::open(out).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(8, 8).0, [0, 0, 0, 0]);
    assert_eq!(image.get_pixel(15, 8).0, [255, 0, 0, 128]);
    assert_eq!(image.get_pixel(12, 8).0, [0, 255, 0, 128]);
    assert_eq!(image.get_pixel(4, 8).0, [0, 0, 0, 0]);
}
#[test]
fn invalid_annuli_are_diagnosed_even_nested_without_a_canvas() {
    let mut validator = pixelsrc::validate::Validator::new();
    validator.validate_line(1,r##"{type:'sprite',name:'bad',palette:{a:'#ff0000'},regions:{a:{union:[{ring:[0,0,2,3]},{arc:[0,0,2.5,1,0,90]}]}}}"##);
    assert_eq!(validator.issues().iter().filter(|i| i.message.contains("ring/arc")).count(), 2);
}
