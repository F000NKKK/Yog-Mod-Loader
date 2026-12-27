//! Compile unchanged VLSI class sources to Rust with no JNI or host runtime.
//! Initial fixtures are authored sources from Yog-VLSI d4c7344; the
//! unchanged analog face and column are from Yog-VLSI 6fbaeaaf.

mod support;

use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

const FIXTURES: &[(&str, &str)] = &[
    (
        "RepeaterRule.ys",
        include_str!("fixtures/native_classes/RepeaterRule.ys"),
    ),
    (
        "FaceDirection.ys",
        include_str!("fixtures/native_classes/FaceDirection.ys"),
    ),
    (
        "BlockCode.ys",
        include_str!("fixtures/native_classes/BlockCode.ys"),
    ),
    (
        "BoardGeometry.ys",
        include_str!("fixtures/native_classes/BoardGeometry.ys"),
    ),
    (
        "CellElectrical.ys",
        include_str!("fixtures/native_classes/CellElectrical.ys"),
    ),
    (
        "PowerBeforeWire.ys",
        include_str!("fixtures/native_classes/PowerBeforeWire.ys"),
    ),
    (
        "PowerReception.ys",
        include_str!("fixtures/native_classes/PowerReception.ys"),
    ),
    (
        "WireTopology.ys",
        include_str!("fixtures/native_classes/WireTopology.ys"),
    ),
    (
        "WireScratch.ys",
        include_str!("fixtures/native_classes/WireScratch.ys"),
    ),
    (
        "CellRankColumn.ys",
        include_str!("fixtures/native_classes/CellRankColumn.ys"),
    ),
];

#[test]
fn unchanged_vlsi_classes_compile_and_own_their_fields_without_a_runtime() {
    let files: Vec<_> = FIXTURES
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let generated = lower_project(&files).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.exports.is_empty());
    assert!(!generated.code.contains("JNI"));
    assert!(generated.code.contains("Vec<i32>"));
    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work = std::env::temp_dir().join(format!("yog-native-class-{}-{run}", std::process::id()));
    fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            "{}\n{}",
            generated.code,
            include_str!("fixtures/native_classes/driver.rs.txt")
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "generated Rust rejected:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let result = Command::new(&exe).output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn unsupported_class_semantics_do_not_emit_partial_rust() {
    for source in [
        "public class A { private i32 x = 1; public i32 X => this.x; }",
        "public sealed class A { public i32 X { get; set; } }",
        "public sealed class A { private i32[] x; public A(i32[] a) { this.x = a; } }",
        "public sealed class A { private i32 x; public A(i32 a) { if (a > 0) { this.x = a; } else { this.x = 0; } } }",
        "public sealed class A { private i32[] x = new i32[2]; public readonly i32[] Expose() => this.x; }",
        "public sealed class A { public readonly i32[] Expose(in i32[] values) => values; }",
        "public sealed class A { public i32 F(f32 x) => Math.Sign(x); }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
}

#[test]
fn rejects_borrowed_object_escape_and_mutation() {
    let source = NativeSource {
        name: "Value.ys",
        text: "public sealed class Value { private i32 x = 1; public i32 Count => this.x; public readonly i32 Read() => this.x; public void Change() { this.x = 2; } }",
    };
    for text in [
        "public sealed class Reader { public void Bad(in Value value) { value.Change(); } }",
        "public sealed class Reader { public readonly Value Bad(in Value value) => value; }",
        "public sealed class Reader { public readonly i32 Bad(in Value value) { let alias = value; return alias.Count; } }",
    ] {
        let reader = NativeSource {
            name: "Reader.ys",
            text,
        };
        assert!(lower_project(&[source, reader]).is_err(), "{text}");
    }
}

#[test]
fn block_getters_and_indexers_preserve_readonly_native_values() {
    let source = r#"
        public sealed class Range {
            private readonly i32 _limit;
            public Range(i32 limit) { _limit = limit; }
            private readonly i32 Minimum() => 0;
            private i32 Floor { get { if (_limit < 0) { return Minimum(); } return _limit; } }
            public i32 Count { get { let n = Floor; return n + 1; } }
            public readonly i32 Read(i32 index) => this[index];
            public i32 this[i32 index] {
                get { if (index < 0 || index >= Count) { return -1; }
                    let value = index * 2; return value; }
            }
        }"#;
    let reader = r#"public sealed class Reader {
        public readonly i32 Read(in Range value, i32 index) => value[index];
        public readonly i32 Owned(i32 limit, i32 index) {
            let value = new Range(limit);
            return value[index];
        }
    }"#;
    let generated = lower_project(&[
        NativeSource {
            name: "Range.ys",
            text: source,
        },
        NativeSource {
            name: "Reader.ys",
            text: reader,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.code.contains("pub fn ys_Count(&self) -> i32"));
    assert!(
        generated
            .code
            .contains("pub fn ys_get_Item(&self, mut v_index: i32) -> i32")
    );
    assert!(!generated.code.contains("f_Count:"));
    let dir = std::env::temp_dir().join(format!("yog-native-block-getters-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("probe.rs");
    fs::write(
        &input,
        format!(
            "{}\n{}",
            generated.code,
            r#"
fn main() {
    for limit in -32..=255 {
        let v = YsRange::new(limit);
        let reader = YsReader::new();
        let count = limit.max(0) + 1;
        assert_eq!(v.ys_Count(), count);
        assert_eq!(std::mem::size_of::<YsRange>(), 4);
        for i in -2..=count+2 {
            let expected = if i < 0 || i >= count { -1 } else { i * 2 };
            assert_eq!(v.ys_get_Item(i), expected);
            assert_eq!(v.ys_Read(i), expected);
            assert_eq!(reader.ys_Read(&v, i), expected);
            assert_eq!(reader.ys_Owned(limit, i), expected);
        }
    }
}
"#
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
    let result = support::run(
        &[("Range.ys", source), ("Reader.ys", reader)],
        r#"((java.util.function.Supplier<String>) () -> {
        for (int limit = -32; limit <= 255; limit++) {
            var v = new t.RangeScript.Range(limit);
            var reader = new t.ReaderScript.Reader();
            int count = Math.max(0, limit) + 1;
            if (v.Count() != count) return "count";
            for (int i = -2; i <= count + 2; i++) {
                int expected = i < 0 || i >= count ? -1 : i * 2;
                if (v.get_Item(i) != expected || v.Read(i) != expected || reader.Read(v, i) != expected || reader.Owned(limit, i) != expected) return "index";
            }
        }
        return "PASS";
    }).get()"#,
    );
    if let Some(result) = result {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn block_getters_reject_mutable_receiver_operations() {
    for source in [
        "public sealed class A { private i32 x = 1; public i32 X { get { x = 2; return x; } } }",
        "public sealed class A { private i32 x = 1; private void Reset() { x = 0; } public i32 X { get { Reset(); return x; } } }",
        "public sealed class A { private i32 x = 1; public i32 this[i32 i] { get { x = i; return x; } } }",
        "public sealed class A { private i32 x = 1; private i32 Reset() { x = 0; return x; } public i32 X => this.Reset(); }",
    ] {
        assert!(lower("A.ys", source).is_err(), "{source}");
    }
}

#[test]
fn native_indexer_reads_reject_unsupported_signatures_and_visibility() {
    let source = NativeSource {
        name: "Value.ys",
        text: "public sealed class Value { private i32 this[i32 i] { get { return i; } } }",
    };
    let reader = NativeSource {
        name: "Reader.ys",
        text: "public sealed class Reader { public readonly i32 Bad(in Value value) => value[0]; }",
    };
    assert!(lower_project(&[source, reader]).is_err());
    for text in [
        "public sealed class A { public i32 this[i64 i] { get { return 0; } } }",
        "public sealed class A { public i32 this[i32 i, i32 j] { get { return i; } } }",
        "public sealed class A { public i32 this[i32 i] { get { return i; } set { } } }",
        "public sealed class A { public i32 this[i32 i] { get { return i; } } public i32 this[i64 i] { get { return 0; } } }",
        "public sealed class A { public i32 this[i32 i] { get { return i; } } public void Bad() { this[0] = 2; } }",
    ] {
        assert!(lower("A.ys", text).is_err(), "{text}");
    }
}

#[test]
fn unchanged_vlsi_record_column_indexer_is_a_checked_value_read() {
    let face = include_str!("fixtures/native_classes/AnalogCableFace.ys");
    let column = include_str!("fixtures/native_classes/AnalogCableFaceColumn.ys");
    let reader = r#"
        public sealed class FaceReader {
            public readonly AnalogCableFace Read(in AnalogCableFaceColumn column, i32 index) => column[index];
            public readonly i32 Rank(in AnalogCableFaceColumn column, i32 index) => column[index].Rank;
            public readonly i32 Owned(i32 rank, i32 face) {
                let values = new PairColumn(rank, face);
                return values[0].Face;
            }
            public readonly i32 NestedRank(in NestedColumn values, i32 index) => values[index].First.Rank;
            public readonly i32 Take(AnalogCableFace[] faces, i32 count) {
                let column = new AnalogCableFaceColumn(move faces, count);
                return column[count - 1].Rank;
            }
            public readonly i32 Empty() {
                let column = new AnalogCableFaceColumn(new AnalogCableFace[0], 0);
                return column.Count;
            }
        }
    "#;
    let pair = r#"
        public sealed class PairColumn {
            private readonly AnalogCableFace _face;
            public PairColumn(i32 rank, i32 face) { _face = new AnalogCableFace(rank, face); }
            public AnalogCableFace this[i32 index] { get => new AnalogCableFace(_face.Rank + index, _face.Face); }
            public readonly i32 ReadLocal() => this[0].Rank;
        }
    "#;
    let nested = r#"
        public sealed class NestedColumn {
            private readonly AnalogCableFace _face;
            public NestedColumn(i32 rank, i32 face) { _face = new AnalogCableFace(rank, face); }
            public FacePair this[i32 index] { get => new FacePair(new AnalogCableFace(_face.Rank + index, _face.Face), _face); }
        }
    "#;
    let sources = [
        ("AnalogCableFace.ys", face),
        ("AnalogCableFaceColumn.ys", column),
        ("PairColumn.ys", pair),
        (
            "FacePair.ys",
            "public record FacePair(AnalogCableFace First, AnalogCableFace Second);",
        ),
        ("NestedColumn.ys", nested),
        ("FaceReader.ys", reader),
    ];
    let input: Vec<_> = sources
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let generated = lower_project(&input).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(generated.exports.is_empty());
    assert!(!generated.code.contains("JNI"));
    assert!(
        generated
            .code
            .contains("YsAnalogCableFaceColumn::new(v_faces, v_count)")
    );
    assert!(generated.code.contains("Vec::<YsAnalogCableFace>::new()"));
    let dir = std::env::temp_dir().join(format!("yog-native-face-column-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("probe.rs");
    fs::write(
        &file,
        format!(
            "{}\n{}",
            generated.code,
            r#"
fn main() {
    let reader=YsFaceReader::new();
    assert_eq!(reader.ys_Empty(),0);
    for count in 1..=96 {
        let faces: Vec<_>=(0..count).map(|i|YsAnalogCableFace::new(i*31-count,i%6)).collect();
        let column=YsAnalogCableFaceColumn::new(faces.clone(),count);
        assert_eq!(column.ys_Count(),count);
        assert_eq!(reader.ys_Take(faces,count),(count-1)*31-count);
        for i in 0..count {
            let v=reader.ys_Read(&column,i);
            assert_eq!(v.ys_Rank(),i*31-count);
            assert_eq!(v.ys_Face(),i%6);
            assert_eq!(reader.ys_Rank(&column,i),v.ys_Rank());
            assert_eq!(reader.ys_Owned(v.ys_Rank(),v.ys_Face()),v.ys_Face());
            assert_eq!(YsPairColumn::new(v.ys_Rank(),v.ys_Face()).ys_ReadLocal(),v.ys_Rank());
            assert_eq!(reader.ys_NestedRank(&YsNestedColumn::new(v.ys_Rank(),v.ys_Face()),i),v.ys_Rank()+i);
        }
    }
}
"#
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&file)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
    let result = support::run(
        &sources,
        r#"((java.util.function.Supplier<String>) () -> {
        var reader=new t.FaceReaderScript.FaceReader();
        if(reader.Empty()!=0)return "empty";
        for(int count=1;count<=96;count++){
            var faces=new t.AnalogCableFaceScript.AnalogCableFace[count];
            for(int i=0;i<count;i++)faces[i]=new t.AnalogCableFaceScript.AnalogCableFace(i*31-count,i%6);
            var column=new t.AnalogCableFaceColumnScript.AnalogCableFaceColumn(faces,count);
            if(column.Count()!=count||reader.Take(faces,count)!=(count-1)*31-count)return "count or move";
            for(int i=0;i<count;i++){
                var v=reader.Read(column,i);
                if(v.Rank()!=i*31-count || v.Face()!=i%6 || reader.Rank(column,i)!=v.Rank() || reader.Owned(v.Rank(),v.Face())!=v.Face() || new t.PairColumnScript.PairColumn(v.Rank(),v.Face()).ReadLocal()!=v.Rank() || reader.NestedRank(new t.NestedColumnScript.NestedColumn(v.Rank(),v.Face()),i)!=v.Rank()+i)return "face";
            }
        }
        return "PASS";
    }).get()"#,
    );
    if let Some(result) = result {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn record_indexer_reads_do_not_expose_private_or_non_value_results() {
    let face = NativeSource {
        name: "Face.ys",
        text: "public record Face(i32 Rank);",
    };
    for (column, reader) in [
        (
            "public sealed class Column { private Face this[i32 i] { get => new Face(i); } }",
            "public sealed class Reader { public readonly Face Bad(in Column c) => c[0]; }",
        ),
        (
            "public sealed class Column { private i32[] a = new i32[2]; public i32[] this[i32 i] { get => a; } }",
            "public sealed class Reader { public readonly i32 Bad(in Column c) => c[0][0]; }",
        ),
    ] {
        let column = NativeSource {
            name: "Column.ys",
            text: column,
        };
        let reader = NativeSource {
            name: "Reader.ys",
            text: reader,
        };
        assert!(lower_project(&[face, column, reader]).is_err());
    }
}

#[test]
fn owned_record_array_constructor_refuses_borrowed_or_uninitialized_storage() {
    let face = NativeSource {
        name: "AnalogCableFace.ys",
        text: include_str!("fixtures/native_classes/AnalogCableFace.ys"),
    };
    let column = NativeSource {
        name: "AnalogCableFaceColumn.ys",
        text: include_str!("fixtures/native_classes/AnalogCableFaceColumn.ys"),
    };
    for text in [
        "public sealed class Reader { public readonly i32 Bad(in AnalogCableFace[] values) { let c = new AnalogCableFaceColumn(move values, 1); return c.Count; } }",
        "public sealed class Reader { public readonly i32 Bad(AnalogCableFace[] values) { let c = new AnalogCableFaceColumn(values, 1); return c.Count; } }",
        "public sealed class Reader { public readonly i32 Bad() { let c = new AnalogCableFaceColumn(new AnalogCableFace[1], 1); return c.Count; } }",
    ] {
        let reader = NativeSource {
            name: "Reader.ys",
            text,
        };
        assert!(lower_project(&[face, column, reader]).is_err(), "{text}");
    }
}
