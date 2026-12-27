//! Unmodified value-model sources from VLSI, compiled by the real native backend.
mod support;

use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower, lower_project};

const RECORDS: &[(&str, &str)] = &[
    (
        "MeshBufferCursor.ys",
        include_str!("fixtures/native_records/MeshBufferCursor.ys"),
    ),
    (
        "CellChangeFactory.ys",
        "public sealed class CellChangeFactory {
            public readonly CellChange Create(i32 index, i32 code) {
                let state = new CellState(code, 1, 2, 3, 4, 5, 6, 7);
                return new CellChange(index, state);
            }
        }",
    ),
    (
        "LongRange.ys",
        "public record LongRange(i64 Start, i64 End) { public readonly i64 Width() => End - Start; }",
    ),
    (
        "AnalogCableFace.ys",
        include_str!("fixtures/native_records/AnalogCableFace.ys"),
    ),
    (
        "AnalogCableRange.ys",
        include_str!("fixtures/native_records/AnalogCableRange.ys"),
    ),
    (
        "AnalogCableRun.ys",
        include_str!("fixtures/native_records/AnalogCableRun.ys"),
    ),
    (
        "CellState.ys",
        include_str!("fixtures/native_records/CellState.ys"),
    ),
    (
        "CellChange.ys",
        include_str!("fixtures/native_records/CellChange.ys"),
    ),
];

#[test]
fn actual_vlsi_records_construct_and_copy_without_heap_objects() {
    let sources: Vec<_> = RECORDS
        .iter()
        .map(|(name, text)| NativeSource { name, text })
        .collect();
    let generated = lower_project(&sources).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!generated.code.contains("Vec<"));
    assert!(!generated.code.contains("Box<"));
    assert!(generated.exports.is_empty());
    for name in ["Create", "Seek", "Advance", "Width"] {
        assert!(
            generated
                .code
                .contains(&format!("#[inline]\npub fn ys_{name}(")),
            "missing hint for {name}"
        );
    }
    let driver = r#"
fn main() {
    for address in 0..=65535 {
        for components in [1, 3] {
            let mut cursor = YsMeshBufferCursor::new(0, 0, 4096, components).ys_Seek(address);
            for k in 0..=components {
                assert_eq!(cursor.ys_Address(), (address + k / components) % 4096);
                assert_eq!(cursor.ys_Component(), k % components);
                cursor = cursor.ys_Advance();
            }
        }
    }
    assert_eq!(std::mem::size_of::<YsLongRange>(), 16);
    let long_range = YsLongRange::new(-7_000_000_000, 5_000_000_000);
    assert_eq!(long_range.ys_Width(), 12_000_000_000);
    assert_eq!(std::mem::size_of::<YsAnalogCableFace>(), 8);
    assert_eq!(std::mem::size_of::<YsAnalogCableRun>(), 32);
    assert_eq!(std::mem::size_of::<YsCellChange>(), 36);
    for v in [i32::MIN, -9, 0, 5, i32::MAX] {
        let span = YsAnalogCableRange::new(v, 42);
        let face = YsAnalogCableFace::new(v, 5);
        let run = YsAnalogCableRun::new(span, span, span, span);
        assert_eq!(run.ys_Cables().ys_Start(), v);
        assert_eq!(run.ys_Inputs().ys_End(), 42);
        assert_eq!(run.ys_AluFaces().ys_Start(), v);
        assert_eq!(run.ys_Outputs().ys_End(), 42);
        assert_eq!(face.ys_Rank(), v);
        assert_eq!(face.ys_Face(), 5);
        let made = YsCellChangeFactory::new().ys_Create(v, 11);
        assert_eq!(made.ys_Index(), v);
        assert_eq!(made.ys_State().ys_Code(), 11);
        let state = YsCellState::new(v,1,2,3,4,5,6,7);
        let changed = YsCellChange::new(v, state.ys_WithCode(11));
        assert_eq!(changed.ys_Index(), v);
        assert_eq!(state.ys_Code(), v);
        let after = changed.ys_State();
        assert_eq!([after.ys_Code(), after.ys_Power(), after.ys_Strong(),after.ys_Weak(),after.ys_Timer(),after.ys_Port(),after.ys_Watched(),after.ys_Points()], [11,1,2,3,4,5,6,7]);
    }
}
"#;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work =
        std::env::temp_dir().join(format!("yog-native-record-{}-{unique}", std::process::id()));
    fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(&input, format!("{}\n{driver}", generated.code)).unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn record_lowering_refuses_reference_payload_and_mutation() {
    for source in [
        "public record Payload(i32[] Data);",
        "public record Payload(string Name);",
        "public record Payload(i32 Value) { public void Change() { } }",
    ] {
        assert!(lower("Payload.ys", source).is_err(), "{source}");
    }
}

#[test]
fn record_construction_requires_exact_positional_components() {
    let record = NativeSource {
        name: "Point.ys",
        text: "public record Point(i32 X, i32 Y);",
    };
    for method in [
        "public readonly Point Make() => new Point(X: 1, Y: 2);",
        "public readonly Point Make() => new Point(1);",
        "public readonly Point Make() => new Point(1, 2) { X = 3 };",
    ] {
        let class = format!("public sealed class Factory {{ {method} }}");
        assert!(
            lower_project(&[
                record,
                NativeSource {
                    name: "Factory.ys",
                    text: &class
                }
            ])
            .is_err(),
            "{method}"
        );
    }
}

#[test]
fn jvm_mesh_cursor_matches_native_and_wire_arithmetic() {
    let source = [(
        "MeshBufferCursor.ys",
        include_str!("fixtures/native_records/MeshBufferCursor.ys"),
    )];
    let Some(result) = support::run(
        &source,
        include_str!("fixtures/native_records/mesh-cursor-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn computed_record_properties_are_value_getters_without_storage() {
    let source = [
        NativeSource {
            name: "Timer.ys",
            text: "public record Timer(i32 Tick) {
                private bool Active => Tick > 0;
                public bool Pending => Active;
                public i32 Next { get => this.Pending ? Tick - 1 : 0; }
                public readonly bool Ready() => Next == 0;
            }",
        },
        NativeSource {
            name: "Envelope.ys",
            text: "public record Envelope(Timer Clock) {
                public Timer Value => Clock;
                public i32 Remaining => Value.Next;
            }",
        },
        NativeSource {
            name: "Reader.ys",
            text: "public sealed class Reader {
                public readonly i32 Read(Envelope value) => value.Value.Next;
            }",
        },
    ];
    let jvm_sources: Vec<_> = source.iter().map(|s| (s.name, s.text)).collect();
    let result = support::run(
        &jvm_sources,
        include_str!("fixtures/native_records/computed-property-driver.java.txt"),
    );
    if let Some(result) = result {
        assert_eq!(result, "PASS");
    }
    let generated = lower_project(&source).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(!generated.code.contains("f_Pending:"));
    assert!(!generated.code.contains("f_Next:"));
    assert!(!generated.code.contains("f_Value:"));
    assert!(generated.code.contains("pub fn ys_Next(&self) -> i32"));
    let driver = r#"
fn main() {
    for tick in 0..=255 {
        let timer = YsTimer::new(tick);
        let envelope = YsEnvelope::new(timer);
        let next = if tick > 0 { tick - 1 } else { 0 };
        assert_eq!(timer.ys_Pending(), tick > 0);
        assert_eq!(timer.ys_Next(), next);
        assert_eq!(timer.ys_Ready(), next == 0);
        assert_eq!(envelope.ys_Remaining(), next);
        assert_eq!(YsReader::new().ys_Read(envelope), next);
        assert_eq!(std::mem::size_of::<YsTimer>(), 4);
        assert_eq!(std::mem::size_of::<YsEnvelope>(), 4);
        assert!(timer == YsTimer::new(tick));
        assert!(timer != YsTimer::new(tick + 1));
    }
}
"#;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "yog-record-property-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("probe.rs");
    fs::write(&input, format!("{}\n{driver}", generated.code)).unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let result = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn computed_record_properties_refuse_storage_and_mutating_accessors() {
    for body in [
        "public i32 Next { get; set; }",
        "public i32 Next { get; }",
        "public i32 Next => field;",
        "public static i32 Next => 5;",
        "public i32 Next { get => Value; init; }",
    ] {
        let source = format!("public record Timer(i32 Value) {{ {body} }}");
        assert!(lower("Timer.ys", &source).is_err(), "{body}");
    }
}

#[test]
fn private_record_property_is_not_an_external_native_accessor() {
    assert!(lower_project(&[
        NativeSource { name: "Timer.ys", text: "public record Timer(i32 Tick) { private bool Active => Tick > 0; }" },
        NativeSource { name: "Reader.ys", text: "public sealed class Reader { public readonly bool Read(Timer timer) => timer.Active; }" },
    ]).is_err());
}
