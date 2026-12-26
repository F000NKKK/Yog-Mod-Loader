//! Exact immutable record equality, against generated Rust and JVM records.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const COORDINATE: &str = include_str!("fixtures/native_record_lists/Coordinate.ys");
const SAMPLE: &str = include_str!("fixtures/native_record_lists/Sample.ys");
const FLOAT_SAMPLE: &str = include_str!("fixtures/native_record_lists/FloatSample.ys");
const EQUALITY: &str = include_str!("fixtures/native_record_lists/RecordEquality.ys");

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
            name: "RecordEquality.ys",
            text: EQUALITY,
        },
    ]
}

#[test]
fn native_exact_record_equality() {
    let code = lower_project(&sources()).unwrap().code;
    assert!(code.contains("impl PartialEq for YsFloatSample"));
    assert!(code.contains(".to_bits()"));
    assert!(code.contains(".contains("));
    let work =
        std::env::temp_dir().join(format!("yog-native-record-equality-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let sample=YsSample::new(YsCoordinate::new(1,2),3);
    let different=YsSample::new(YsCoordinate::new(2,1),3);
    let a=YsFloatSample::new(sample,f32::from_bits(0x7fc00001));
    let b=YsFloatSample::new(YsSample::new(YsCoordinate::new(1,2),3),f32::from_bits(0xffc00002));
    let positive=YsFloatSample::new(sample,0.0);
    let negative=YsFloatSample::new(sample,-0.0);
    let other=YsFloatSample::new(different,f32::from_bits(0x7fc00001));
    let only=YsFloatSample::new(sample,12.5);
    let values=[positive,a,negative,b,other];
    assert!(a==b && positive!=negative && a!=other);
    assert!(YsRecordEquality::ys_Literal());
    assert!(YsRecordEquality::ys_Contains(&values,b));
    assert!(!YsRecordEquality::ys_Contains(&values,only));
    assert_eq!(YsRecordEquality::ys_Find(&values,b),20304);
    assert_eq!(YsRecordEquality::ys_Find(&values,positive),10004);
    assert_eq!(YsRecordEquality::ys_Find(&values,negative),30004);
    assert_eq!(YsRecordEquality::ys_Find(&values,other),50004);
    assert_eq!(YsRecordEquality::ys_Find(&values,only),5);
    assert!(YsRecordEquality::ys_Window(&values,b,1,1));
    assert!(!YsRecordEquality::ys_Window(&values,negative,0,1));
    assert!(YsRecordEquality::ys_Window(&values,negative,2,1));
    assert!(!YsRecordEquality::ys_Window(&values,other,0,4));
    assert!(YsRecordEquality::ys_Window(&values,other,0,i32::MAX));
    assert!(!YsRecordEquality::ys_Window(&values,a,0,0));
    assert_eq!(values[3].ys_Value().to_bits(),0xffc00002);
}}
"#
        ),
    )
    .unwrap();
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
fn same_record_equality_on_actual_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("FloatSample.ys", FLOAT_SAMPLE),
            ("RecordEquality.ys", EQUALITY),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
        var sample=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3);
        var different=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(2,1),3);
        var firstNaN=new t.FloatSampleScript.FloatSample(sample,Float.intBitsToFloat(0x7fc00001));
        var b=new t.FloatSampleScript.FloatSample(new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(1,2),3),Float.intBitsToFloat(0xffc00002));
        var positive=new t.FloatSampleScript.FloatSample(sample,0.0f);
        var negative=new t.FloatSampleScript.FloatSample(sample,-0.0f);
        var other=new t.FloatSampleScript.FloatSample(different,Float.intBitsToFloat(0x7fc00001));
        var only=new t.FloatSampleScript.FloatSample(sample,12.5f);
        var values=new t.FloatSampleScript.FloatSample[]{positive,firstNaN,negative,b,other};
        var list=new dev.yog.script.collections.generic.List<t.FloatSampleScript.FloatSample>();
        for(var value: values) list.Add(value);
        if (!firstNaN.equals(b)||positive.equals(negative)||firstNaN.equals(other)) return "record-equality";
        if (!t.RecordEqualityScript.RecordEquality.Literal()) return "literal";
        if (!t.RecordEqualityScript.RecordEquality.Contains(values,b)||t.RecordEqualityScript.RecordEquality.Contains(values,only)) return "contains";
        int[] actual={t.RecordEqualityScript.RecordEquality.Find(values,b),
          t.RecordEqualityScript.RecordEquality.Find(values,positive),
          t.RecordEqualityScript.RecordEquality.Find(values,negative),
          t.RecordEqualityScript.RecordEquality.Find(values,other),
          t.RecordEqualityScript.RecordEquality.Find(values,only)};
        if (!java.util.Arrays.equals(actual,new int[]{20304,10004,30004,50004,5})) return java.util.Arrays.toString(actual);
        if (!t.RecordEqualityScript.RecordEquality.Window(list,b,1,1)
          ||t.RecordEqualityScript.RecordEquality.Window(list,negative,0,1)
          ||!t.RecordEqualityScript.RecordEquality.Window(list,negative,2,1)
          ||t.RecordEqualityScript.RecordEquality.Window(list,other,0,4)
          ||!t.RecordEqualityScript.RecordEquality.Window(list,other,0,Integer.MAX_VALUE)
          ||t.RecordEqualityScript.RecordEquality.Window(list,firstNaN,0,0)) return "window";
        return Float.floatToRawIntBits(values[3].Value())==0xffc00002 ? "ok" : "mutation";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

#[test]
fn record_window_rejects_unproven_needle_and_borrowed_mutation() {
    for text in [
        "using System.Linq; public sealed class Bad { public bool Test(in FloatSample[] values, Sample sample, f32 value) => values.Reverse().Contains(new FloatSample(sample,value)); }",
        "public sealed class Bad { public bool Test(in List<FloatSample> source, FloatSample needle) => source.Remove(needle); }",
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
