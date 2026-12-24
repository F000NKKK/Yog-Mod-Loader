//! Test the published Rust-facing API as a separate crate, not by concatenating
//! the generated source and its caller into a single module.
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const FACE: NativeSource<'_> = NativeSource {
    name: "AnalogCableFace.ys",
    text: include_str!("fixtures/native_records/AnalogCableFace.ys"),
};
const COLUMN: NativeSource<'_> = NativeSource {
    name: "AnalogCableFaceColumn.ys",
    text: include_str!("fixtures/native_records/AnalogCableFaceColumn.ys"),
};

#[test]
fn rust_mod_links_generated_record_collection_through_public_contract() {
    let source = lower_project(&[COLUMN, FACE]).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(source.code.contains("Vec<YsAnalogCableFace>"));
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("yog-native-link-{}-{nonce}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let generated = dir.join("Models.g.rs");
    fs::write(&generated, source.code).unwrap();
    let library = dir.join("libmodels.rlib");
    let caller = dir.join("mod.rs");
    fs::write(
        &caller,
        r#"
use models::{YsAnalogCableFace, YsAnalogCableFaceColumn};

fn main() {
    let faces = (0..4096).map(|i| YsAnalogCableFace::new(i, i % 6)).collect();
    let column = YsAnalogCableFaceColumn::new(faces, 4096);
    assert_eq!(column.ys_Count(), 4096);
    for rank in 0..column.ys_Count() {
        let face = column.ys_get_Item(rank);
        assert_eq!(face.ys_Rank(), rank);
        assert_eq!(face.ys_Face(), rank % 6);
    }
}
"#,
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let exe = dir.join(format!("mod{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let build = Command::new(&rustc)
            .args([
                "--edition=2024",
                "-D",
                "warnings",
                "--crate-type=rlib",
                "--crate-name=models",
            ])
            .args(flags)
            .arg(&generated)
            .arg("-o")
            .arg(&library)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let link = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings", "--crate-name=mod_probe"])
            .args(flags)
            .arg("--extern")
            .arg(format!("models={}", library.display()))
            .arg(&caller)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            link.status.success(),
            "{}",
            String::from_utf8_lossy(&link.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nonempty_uninitialized_record_arrays_are_not_silently_zero_filled() {
    let invalid = NativeSource {
        name: "Invalid.ys",
        text: "public sealed class Invalid { private AnalogCableFace[] _faces = new AnalogCableFace[5]; public i32 Count => this._faces.Length; }",
    };
    let errors = lower_project(&[FACE, invalid])
        .err()
        .expect("uninitialized reference array");
    assert!(
        errors
            .iter()
            .any(|e| e.to_string().contains("uninitialized elements")),
        "{errors:#?}"
    );
}
