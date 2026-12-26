//! Explicit signed integer/byte casts have identical primitive semantics.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_classes/ByteCasts.ys");

#[test]
fn signed_byte_casts_use_native_storage() {
    let generated = lower("ByteCasts.ys", SOURCE).unwrap().code;
    let directory =
        std::env::temp_dir().join(format!("yog-native-byte-casts-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            "{generated}\n{}",
            include_str!("fixtures/native_classes/byte-casts-driver.rs.txt")
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(&executable).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn signed_byte_casts_match_real_jvm() {
    let Some(result) = support::run(
        &[("ByteCasts.ys", SOURCE)],
        include_str!("fixtures/native_classes/byte-casts-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn checked_byte_casts_do_not_wrap() {
    const CHECKED: &str = "public sealed class ByteChecked { public static u8 Narrow(i64 value) => checked((u8)value); }";
    assert!(lower("ByteChecked.ys", CHECKED).is_err());
    let Some(result) = support::run(
        &[("ByteChecked.ys", CHECKED)],
        r#"((java.util.function.Supplier<String>) () -> {
            for (long value : new long[]{0, 127, 128, 255}) {
                if (t.ByteCheckedScript.ByteChecked.Narrow(value) != value) return "valid";
            }
            for (long value : new long[]{Long.MIN_VALUE, -1, 256, Long.MAX_VALUE}) {
                try { t.ByteCheckedScript.ByteChecked.Narrow(value); return "wrapped"; }
                catch (dev.yog.script.YsPanic expected) { }
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
