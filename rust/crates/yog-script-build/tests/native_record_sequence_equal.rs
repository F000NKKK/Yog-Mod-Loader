//! Exact record windows compare borrowed storage, never an intermediate list.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const FLOAT_SAMPLE: &str = include_str!("fixtures/native_record_lists/FloatSample.ys");
const EQUALITY: &str = include_str!("fixtures/native_record_lists/RecordSequenceEqual.ys");

fn sources() -> [NativeSource<'static>; 4] {
    [
        NativeSource {
            name: "Coordinate.ys",
            text: COORDINATE,
        },
        NativeSource {
            name: "Sample.ys",
            text: SAMPLE,
        },
        NativeSource {
            name: "FloatSample.ys",
            text: FLOAT_SAMPLE,
        },
        NativeSource {
            name: "RecordSequenceEqual.ys",
            text: EQUALITY,
        },
    ]
}

#[test]
fn native_record_sequences_compare_exact_values_and_two_independent_windows() {
    let code = lower_project(&sources()).unwrap().code;
    assert!(code.contains("ys_left == ys_right"));
    assert!(code.contains(".iter().rev().eq("));
    assert!(code.contains(".eq(ys_right.iter().rev())"));
    assert!(!code.contains(".to_vec()"), "{code}");
    assert!(!code.contains("collect::<Vec"), "{code}");
    let work =
        std::env::temp_dir().join(format!("yog-native-record-sequence-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(&input, format!(r#"{code}
fn main() {{
    let sample=YsSample::new(YsCoordinate::new(1,2),3);
    let different=YsSample::new(YsCoordinate::new(2,1),3);
    let nan=YsFloatSample::new(sample,f32::from_bits(0x7fc00001));
    let other_nan=YsFloatSample::new(YsSample::new(YsCoordinate::new(1,2),3),f32::from_bits(0xffc00002));
    let positive=YsFloatSample::new(sample,0.0);
    let negative=YsFloatSample::new(sample,-0.0);
    let other=YsFloatSample::new(different,f32::from_bits(0x7fc00001));
    let values=[nan,positive,negative,other];
    let equal=[other_nan,positive,negative,other];
    let reversed=[other,negative,positive,other_nan];
    let mismatch=[other_nan,negative,negative,other];
    assert!(YsRecordSequenceEqual::ys_Equal(&values,&equal));
    assert!(YsRecordSequenceEqual::ys_ListEqual(&values,&equal));
    assert!(YsRecordSequenceEqual::ys_BothReverse(&values,&equal));
    assert!(YsRecordSequenceEqual::ys_ReverseLeft(&values,&reversed));
    assert!(YsRecordSequenceEqual::ys_ReverseRight(&values,&reversed));
    assert!(!YsRecordSequenceEqual::ys_Equal(&values,&mismatch));
    assert!(!YsRecordSequenceEqual::ys_Equal(&values,&equal[..3]));
    assert!(!YsRecordSequenceEqual::ys_Equal(&values[..1],&[other]));
    assert!(YsRecordSequenceEqual::ys_Equal(&[],&[]));
    assert!(!YsRecordSequenceEqual::ys_ReverseRight(&[],&values));
    for skip in [i32::MIN,-1,0,1,2,4,5,i32::MAX] {{
        for take in [i32::MIN,-1,0,1,2,4,5,i32::MAX] {{
            for tail in [i32::MIN,-1,0,1,2,4,5,i32::MAX] {{
                for trim in [i32::MIN,-1,0,1,2,4,5,i32::MAX] {{
                    let left=values.iter().skip(skip.max(0) as usize).take(take.max(0) as usize).copied().collect::<Vec<_>>();
                    let start=reversed.len().saturating_sub(tail.max(0) as usize);
                    let end=reversed.len().saturating_sub(trim.max(0) as usize).max(start);
                    let expected=left.iter().rev().eq(reversed[start..end].iter());
                    assert_eq!(YsRecordSequenceEqual::ys_Windows(&values,&reversed,skip,take,tail,trim),expected);
                }}
            }}
        }}
        assert!(YsRecordSequenceEqual::ys_SelfWindow(&values,skip));
    }}
    assert_eq!(values[0].ys_Value().to_bits(),0x7fc00001);
    assert_eq!(equal[0].ys_Value().to_bits(),0xffc00002);
}}
"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(std::process::Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn actual_jvm_record_sequence_semantics_match_native() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("FloatSample.ys", FLOAT_SAMPLE),
            ("RecordSequenceEqual.ys", EQUALITY),
        ],
        include_str!("fixtures/native_record_lists/sequence_equal_driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn record_sequence_equal_rejects_unproven_effects_and_reference_elements() {
    for text in [
        "using System.Linq; public sealed class Bad { public bool Test(in FloatSample[] left, in FloatSample[] right) => left.Where(x => true).SequenceEqual(in right); }",
        "using System.Linq; public sealed class Bad { public bool Test(in FloatSample[] left, in FloatSample[] right, i32 count) => left.SequenceEqual(right.Take(count / 0)); }",
        "using System.Linq; public sealed class Bad { public bool Test(in FloatSample[] left) => left.SequenceEqual(new FloatSample[] {}); }",
        "using System.Linq; public sealed class Bad { public bool Test(in Bad[] left, in Bad[] right) => left.SequenceEqual(in right); }",
        "public static class Enumerable { public static bool SequenceEqual<T>(this in T[] left, in T[] right) => false; } public sealed class Bad { public bool Test(in FloatSample[] left, in FloatSample[] right) => left.SequenceEqual(in right); }",
    ] {
        let inputs = sources();
        assert!(
            lower_project(&[
                inputs[0],
                inputs[1],
                inputs[2],
                NativeSource {
                    name: "Bad.ys",
                    text
                }
            ])
            .is_err(),
            "{text}"
        );
    }
}

#[test]
#[ignore = "local release comparison with the explicit materialization workaround"]
fn borrowed_record_window_equality_cost() {
    let inputs = sources();
    let code = lower_project(&[
        inputs[0],
        inputs[1],
        inputs[2],
        NativeSource {
            name: "RecordSequenceBenchmark.ys",
            text: include_str!("fixtures/native_record_lists/RecordSequenceBenchmark.ys"),
        },
    ])
    .unwrap()
    .code;
    let work = std::env::temp_dir().join(format!(
        "yog-native-record-sequence-bench-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_record_lists/sequence_equal_bench.rs.txt")
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let result = std::process::Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings", "-O"])
        .arg(&input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{code}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(work).unwrap();
}
