//! An ordinary inline hint for native checked straight-line value methods.
mod support;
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
    (
        "InlineScalarInitializer.ys",
        include_str!("fixtures/native_inline/InlineScalarInitializer.ys"),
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
    for name in [
        "Shade",
        "Arithmetic",
        "Replace",
        "Constant",
        "Combined",
        "Decode",
        "Wrap",
    ] {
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
        "RepeatedWrite",
        "Unbounded",
    ] {
        assert!(code.contains(&format!("fn ys_{name}(")));
        assert!(!code.contains(&format!("#[inline]\npub fn ys_{name}(")));
        assert!(!code.contains(&format!("#[inline]\nfn ys_{name}(")));
    }
    assert!(code.contains("#[inline]\npub fn new(mut v_low: u16, mut v_high: i32)"));
    assert!(code.contains("#[inline]\npub fn new(v_X: f32, v_Y: f32, v_Z: f32)"));
    assert!(code.contains("#[inline]\npub fn ys_X(&self) -> f32"));
    assert!(!code.contains("inline(always)"));

    let directory = std::env::temp_dir().join(format!("yog-native-inline-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let library = directory.join("generated.rs");
    let driver = directory.join("driver.rs");
    std::fs::write(&library, code).unwrap();
    std::fs::write(
        &driver,
        r#"
use generated::{YsFaceLighting, YsInlineBoundary, YsInlineScalarInitializer, YsViewVertex};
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
    let probe=vertex([0.0;3]);
    for value in 0..=65535 {
        assert_eq!(probe.ys_Wrap(value),value % 256);
        assert_eq!(YsInlineBoundary::ys_Decode(value >> 8,value & 255),value);
    }
    let mut random=0x9E3779B9u32;
    for _ in 0..32768{
        let mut next=|| {random^=random<<13;random^=random>>17;random^=random<<5;f32::from_bits(random)};
        let [a,b,c]=std::array::from_fn(|_|std::array::from_fn(|_|next()));
        let actual=lighting.ys_Shade(vertex(a),vertex(b),vertex(c));
        assert_eq!(actual.to_bits(),reference(a,b,c).to_bits());
    }
    let mut boundary=YsInlineBoundary::new();
    assert_eq!(YsInlineBoundary::ys_Decode(255,255),65535);
    assert_eq!(boundary.ys_Arithmetic(2.0,4.0),3.0);
    assert_eq!(boundary.ys_Iteration(2.0),20.0);
    assert_eq!(boundary.ys_Allocation(7.5),7.5);
    assert_eq!(boundary.ys_Borrowed(&[8.0]),8.0);
    assert_eq!(boundary.ys_MutableReceiver(8.0),9.0);
    assert_eq!(boundary.ys_Branch(-5.0),5.0);
    assert_eq!(boundary.ys_Constant(),12);
    assert_eq!(boundary.ys_Unbounded(),45);
    assert_eq!(YsInlineScalarInitializer::new(65535,-32768).ys_Combined(),32767);
    let mut buffer=[0u16,1,2];
    let pointer=buffer.as_ptr();
    assert_eq!(boundary.ys_Replace(&mut buffer,1,65535),65535);
    assert_eq!(boundary.ys_Replace(&mut buffer,-1,42),42);
    assert_eq!(boundary.ys_Replace(&mut buffer,3,42),42);
    assert_eq!(buffer,[0,65535,2]);
    assert_eq!(boundary.ys_RepeatedWrite(&mut buffer,7),7);
    assert_eq!(buffer,[7,7,7]);
    assert_eq!(buffer.as_ptr(),pointer);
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

#[test]
fn shared_constant_resolves_identically_on_the_jvm() {
    let Some(result) = support::run(
        SOURCES,
        r#"
((java.util.function.Supplier<String>) () -> {
    var vertex = new t.ViewVertexScript.ViewVertex(0.0f,0.0f,0.0f);
    for (int value = 0; value <= 65535; value++) {
        if (vertex.Wrap(value) != value % 256 ||
            t.InlineBoundaryScript.InlineBoundary.Decode(value >> 8, value & 255) != value)
            return "mismatch";
    }
    return "PASS";
}).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
