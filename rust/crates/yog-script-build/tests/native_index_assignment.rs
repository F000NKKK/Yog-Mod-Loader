//! Owned array compound assignments preserve JVM's index/read/write order.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::lower;

const SOURCE: &str = r#"
public sealed class IndexedWrite {
    private i32 _effects = 0;
    private i32 Index(i32 index) { _effects = _effects * 10 + 1; return index; }
    private i32 Value(i32 value) { _effects = _effects * 10 + 2; return value; }
    public i32 Effects => _effects;
    public i32 Set() {
        let mut values = new i32[2];
        values[Index(0)] = Value(7);
        return values[0];
    }
    public i32 Add() {
        let mut values = new i32[2];
        values[0] = 3;
        values[Index(0)] += Value(4);
        return values[0];
    }
    public i32 ListWrite() {
        let mut values = new List<i32>();
        values.Add(1);
        values[Index(0)] += Value(4);
        values[Index(0)] = Value(7);
        return values[0];
    }
    public i64 WideShift() {
        let mut values = new i64[1];
        values[0] = 4294967296;
        values[Index(0)] <<= Value(65);
        values[Index(0)] >>= Value(-63);
        return values[0];
    }
    public void InvalidSet() {
        let mut values = new i32[1];
        values[Index(-1)] = Value(9);
    }
    public void InvalidAdd() {
        let mut values = new i32[1];
        values[Index(-1)] += Value(9);
    }
    public i32 Bitwise() {
        let mut values = new i32[2];
        values[0] = 1;
        values[Index(0)] |= Value(4);
        values[Index(0)] <<= Value(33);
        return values[0];
    }
}
"#;

#[test]
fn native_owned_arrays_evaluate_index_once_before_value() {
    let generated = lower("IndexedWrite.ys", SOURCE).unwrap().code;
    let directory = std::env::temp_dir().join(format!(
        "yog-native-index-assignment-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        format!(
            "{generated}\n{}",
            include_str!("fixtures/native_classes/indexed-write-driver.rs.txt")
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for options in [&[][..], &["-O"][..]] {
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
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
fn jvm_owned_arrays_have_the_same_effect_order() {
    let Some(result) = support::run(
        &[("IndexedWrite.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var model = new t.IndexedWriteScript.IndexedWrite();
        if(model.Set()!=7 || model.Effects()!=12)return "set";
        if(model.Add()!=7 || model.Effects()!=1212)return "compound";
        if(model.Bitwise()!=10 || model.Effects()!=12121212)return "bitwise";
        var list = new t.IndexedWriteScript.IndexedWrite();
        if(list.ListWrite()!=7 || list.Effects()!=1212)return "list";
        var wide = new t.IndexedWriteScript.IndexedWrite();
        if(wide.WideShift()!=4294967296L || wide.Effects()!=1212)return "wide shift";
        var failed = new t.IndexedWriteScript.IndexedWrite();
        try { failed.InvalidSet(); return "invalid set"; } catch (RuntimeException expected) {}
        if(failed.Effects()!=12)return "invalid set order";
        try { failed.InvalidAdd(); return "invalid add"; } catch (RuntimeException expected) {}
        return failed.Effects()==121?"PASS":"invalid add order";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
