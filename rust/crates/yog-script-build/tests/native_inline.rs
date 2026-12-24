//! An ordinary inline hint for native checked straight-line value methods.
use std::process::Command;

use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: &[(&str, &str)] = &[
    (
        "ViewVertex.ys",
        include_str!("fixtures/native_inline/ViewVertex.ys"),
    ),
    (
        "FaceLighting.ys",
        include_str!("fixtures/native_inline/FaceLighting.ys"),
    ),
    (
        "InlineBoundary.ys",
        include_str!("fixtures/native_inline/InlineBoundary.ys"),
    ),
];

#[test]
fn hints_straight_line_value_methods_without_marking_loops_or_ownership() {
    let files: Vec<_> = SOURCES
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let code = lower_project(&files)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    for name in ["Shade", "Arithmetic"] {
        assert!(
            code.contains(&format!("#[inline]\npub fn ys_{name}(")),
            "no inline hint for {name}"
        );
    }
    for name in [
        "Illuminate",
        "Iteration",
        "Allocation",
        "Borrowed",
        "MutableReceiver",
        "Branch",
    ] {
        assert!(code.contains(&format!("fn ys_{name}(")));
        assert!(!code.contains(&format!("#[inline]\npub fn ys_{name}(")));
        assert!(!code.contains(&format!("#[inline]\nfn ys_{name}(")));
    }
    assert!(!code.contains("inline(always)"));

    let directory = std::env::temp_dir().join(format!("yog-native-inline-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let library = directory.join("generated.rs");
    let driver = directory.join("driver.rs");
    std::fs::write(&library, code).unwrap();
    std::fs::write(
        &driver,
        r#"
use generated::{YsFaceLighting, YsInlineBoundary, YsViewVertex};
fn vertex(value: [f32;3]) -> YsViewVertex {
    YsViewVertex::new(value[0],value[1],value[2])
}
fn reference(a:[f32;3],b:[f32;3],c:[f32;3])->f32 {
    let light = [-0.4f32, 0.6, 0.7];
    let length=light.iter().map(|x|x*x).sum::<f32>().sqrt();
    let light=light.map(|x|x/length);
    let u=[0,1,2].map(|i|b[i]-a[i]);
    let v=[0,1,2].map(|i|c[i]-a[i]);
    let n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]];
    let len=n.iter().map(|x|x*x).sum::<f32>().sqrt().max(1e-6);
    let lit=n.iter().zip(light).map(|(n,l)|n*l).sum::<f32>()/len;
    0.3+(1.0-0.3)*lit.max(0.0)
}
fn main(){
    let lighting=YsFaceLighting::new();
    let mut random=0x9E3779B9u32;
    for _ in 0..32768{
        let mut next=|| {random^=random<<13;random^=random>>17;random^=random<<5;f32::from_bits(random)};
        let [a,b,c]=std::array::from_fn(|_|std::array::from_fn(|_|next()));
        let actual=lighting.ys_Shade(vertex(a),vertex(b),vertex(c));
        assert_eq!(actual.to_bits(),reference(a,b,c).to_bits());
    }
    let mut boundary=YsInlineBoundary::new();
    assert_eq!(boundary.ys_Arithmetic(2.0,4.0),3.0);
    assert_eq!(boundary.ys_Iteration(2.0),20.0);
    assert_eq!(boundary.ys_Allocation(7.5),7.5);
    assert_eq!(boundary.ys_Borrowed(&[8.0]),8.0);
    assert_eq!(boundary.ys_MutableReceiver(8.0),9.0);
    assert_eq!(boundary.ys_Branch(-5.0),5.0);
}
"#,
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rlib = directory.join("libgenerated.rlib");
    let executable = directory.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
    // Exercise the real two-crate boundary, not a single Rust unit.
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "--crate-type=rlib",
                "--crate-name=generated",
            ])
            .args(flags)
            .arg(&library)
            .arg("-o")
            .arg(&rlib)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&driver)
            .arg("--extern")
            .arg(format!("generated={}", rlib.display()))
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&executable).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
}
