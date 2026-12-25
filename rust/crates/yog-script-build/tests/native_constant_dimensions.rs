//! Equivalent Rust/JVM field initialization for checked constant dimensions.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

const SOURCES: &[(&str, &str)] = &[
    (
        "GraphChipIndex.ys",
        "public sealed class GraphChipIndex { public const i32 SlotCount = 256; }",
    ),
    ("GraphPoint.ys", "public record GraphPoint(f32 X, f32 Y);"),
    (
        "GraphPositionIndex.ys",
        r#"public sealed class GraphPositionIndex {
            private bool[] _present = new bool[GraphChipIndex.SlotCount];
            private f32[] _coordinates = new f32[GraphChipIndex.SlotCount * 2];
            public readonly i32 Capacity => _present.Length;
            public readonly bool Contains(i32 slot) => _present[slot];
            public readonly GraphPoint Position(i32 slot) {
                let offset = slot * 2;
                return new GraphPoint(_coordinates[offset], _coordinates[offset + 1]);
            }
            public void Set(i32 slot, GraphPoint position) {
                let offset = slot * 2;
                _coordinates[offset] = position.X;
                _coordinates[offset + 1] = position.Y;
                _present[slot] = true;
            }
        }"#,
    ),
    (
        "ConstSized.ys",
        r#"public sealed class ConstSized {
            private i32[] _values = new i32[(Capacity << 1) + (GraphChipIndex.SlotCount & 3)];
            private i32 _wrap = 2147483647 + 1;
            private i32 _bits = ~(-Capacity);
            private i32[] _from;
            public const i32 Capacity = 8;
            public ConstSized(i32 Capacity) { _from = new i32[Capacity]; }
            public ConstSized() { _from = new i32[ConstSized.Capacity + 1]; }
            public readonly i32 Length => _values.Length;
            public readonly i32 FromLength => _from.Length;
            public readonly i32 Wrap => _wrap;
            public readonly i32 Bits => _bits;
        }"#,
    ),
];

#[test]
fn constant_dimensions_compile_to_real_rust_and_preserve_owned_arrays() {
    let files: Vec<_> = SOURCES
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let generated = lower_project(&files).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.code.contains("YsGraphChipIndex::k_SlotCount"));
    assert!(generated.code.contains("wrapping_mul(2i32)"));
    assert!(!generated.code.contains("JNI"));
    let work = std::env::temp_dir().join(format!(
        "yog-native-constant-dimensions-{}",
        std::process::id()
    ));
    fs::create_dir_all(&work).unwrap();
    let source = work.join("probe.rs");
    fs::write(
        &source,
        format!(
            "{}\n{}",
            generated.code,
            r#"fn main() {
                let mut a = YsGraphPositionIndex::new();
                let b = YsGraphPositionIndex::new();
                assert_eq!(a.ys_Capacity(), 256);
                assert_eq!(b.ys_Capacity(), 256);
                for slot in 0..256 {
                    assert!(!a.ys_Contains(slot));
                    a.ys_Set(slot,YsGraphPoint::new(-0.0, f32::from_bits(0x7fc0_0000 + slot as u32)));
                    assert!(a.ys_Contains(slot));
                    assert_eq!(a.ys_Position(slot).ys_X().to_bits(),0x80000000);
                    assert_eq!(a.ys_Position(slot).ys_Y().to_bits(),0x7fc00000 + slot as u32);
                    assert!(!b.ys_Contains(slot));
                }
                let custom=YsConstSized::new(5);
                let default=YsConstSized::new_overload_1();
                for s in [&custom,&default] {
                    assert_eq!(s.ys_Length(),16);
                    assert_eq!(s.ys_Wrap(),i32::MIN);
                    assert_eq!(s.ys_Bits(),7);
                }
                assert_eq!(custom.ys_FromLength(),5);
                assert_eq!(default.ys_FromLength(),9);
            }"#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&exe).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn same_dimensions_and_float_storage_on_real_jvm() {
    let Some(result) = support::run(
        &SOURCES[..3],
        r#"((java.util.function.Supplier<String>) () -> {
            var first=new t.GraphPositionIndexScript.GraphPositionIndex();
            var second=new t.GraphPositionIndexScript.GraphPositionIndex();
            if(first.Capacity()!=256 || second.Capacity()!=256) return "capacity";
            for(int i=0;i<256;i++) {
                if(first.Contains(i)) return "initial state";
                first.Set(i,new t.GraphPointScript.GraphPoint(-0.0f,Float.intBitsToFloat(0x7fc00000+i)));
                var p=first.Position(i);
                if(!first.Contains(i)||second.Contains(i)||Float.floatToRawIntBits(p.X())!=0x80000000||
                    Float.floatToRawIntBits(p.Y())!=0x7fc00000+i) return "position";
            }
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn same_constant_arithmetic_and_shadowing_on_real_jvm() {
    let Some(result) = support::run_warned(
        &[SOURCES[0], SOURCES[3]],
        r#"((java.util.function.Supplier<String>) () -> {
            var custom=new t.ConstSizedScript.ConstSized(5);
            var def=new t.ConstSizedScript.ConstSized();
            for(var c : new t.ConstSizedScript.ConstSized[]{custom,def})
                if(c.Length()!=16||c.Wrap()!=Integer.MIN_VALUE||c.Bits()!=7) return "constant operations "+c.Length()+" "+c.Wrap()+" "+c.Bits();
            return custom.FromLength()==5 && def.FromLength()==9 ? "PASS" : "constructor";
        }).get()"#,
        &["YS0013"], // The constructor intentionally shadows the constant.
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn unproven_receiver_or_call_initializers_are_still_rejected() {
    for source in [
        "public sealed class A { private i32 n = 2; private i32[] a = new i32[n]; public i32 Count => a.Length; }",
        "public sealed class A { private i32 n = 2; private i32[] a = new i32[this.n]; public i32 Count => a.Length; }",
        "public sealed class A { private static i32 Size() => 3; private i32[] a = new i32[Size()]; public i32 Count => a.Length; }",
        "public sealed class A { private i32[] a = new i32[1 / 0]; public i32 Count => a.Length; }",
        "public sealed class A { private i32[] a; public A(i32 n) { a = new i32[n + 1]; } public i32 Count => a.Length; }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}
