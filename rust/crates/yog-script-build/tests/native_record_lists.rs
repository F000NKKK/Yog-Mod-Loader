//! Native exact nested value-record lists use contiguous storage, without
//! inferring equality or arbitrary owned-class/recursive collection ABI.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const BUFFER: &str = include_str!("fixtures/native_record_lists/SampleBuffer.ys");

fn sources() -> [NativeSource<'static>; 3] {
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
            name: "SampleBuffer.ys",
            text: BUFFER,
        },
    ]
}

#[test]
fn contiguous_nested_value_records_compile_and_execute() {
    let code = lower_project(&sources()).unwrap().code;
    assert!(code.contains("Vec<YsSample>"));
    assert!(code.contains("&[YsSample]"));
    assert!(code.contains(".extend_from_slice("));
    assert!(!code.contains("Box<"));
    let work = std::env::temp_dir().join(format!("yog-native-record-lists-{}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
 assert_eq!(YsSampleBuffer::ys_Run(),30);
 let mut original=vec![YsSample::new(YsCoordinate::new(1,2),3)];
 let mut buffer=YsSampleBuffer::new();
 buffer.ys_Append(&original);
 original[0]=YsSample::new(YsCoordinate::new(8,9),10);
 assert_eq!(buffer.ys_Sum(),6);
 let mut detached=buffer.ys_Detach();
 detached[0]=original[0];
 assert_eq!(buffer.ys_Sum(),6);
 assert_eq!(YsSampleBuffer::ys_CopySum(&detached),51);
 assert_eq!(buffer.ys_Count(),1);
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for options in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(options)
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
fn same_authored_record_collection_on_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("SampleBuffer.ys", BUFFER),
        ],
        "t.SampleBufferScript.SampleBuffer.Run()",
    ) else {
        return;
    };
    assert_eq!(result, "30");
}

#[test]
fn unsupported_record_list_equality_and_aliases_remain_rejected() {
    for text in [
        "public sealed class Bad { public bool Test() { let l = new List<Sample>(); return l.Contains(new Sample(new Coordinate(0,0),0)); } }",
        "public sealed class Bad { public i32 Test(in List<Sample> source) { let other = source; return other.Count; } }",
        "public sealed class Bad { private readonly List<Sample> values = new List<Sample>(); public void Mutate(Sample value) { values[0] = value; } }",
        "public sealed class Bad { public void Mutate(in List<Sample> values, Sample value) { values[0] = value; } }",
        "public sealed class Bad { public List<Sample> Escape() => new List<Sample>(); }",
        "public sealed class Bad { public i32 Test() { let l = new List<List<Sample>>(); return l.Count; } }",
    ] {
        assert!(
            lower_project(&[
                sources()[0],
                sources()[1],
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
