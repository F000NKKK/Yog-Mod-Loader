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

const WINDOW: &str = include_str!("fixtures/native_record_lists/RecordWindow.ys");
fn window_sources() -> [NativeSource<'static>; 3] {
    [
        sources()[0],
        sources()[1],
        NativeSource {
            name: "RecordWindow.ys",
            text: WINDOW,
        },
    ]
}

#[test]
fn record_windows_preserve_order_bounds_and_detached_copy() {
    let code = lower_project(&window_sources()).unwrap().code;
    assert!(code.contains("ys_window"));
    assert!(code.contains("Vec<YsSample>"));
    let work =
        std::env::temp_dir().join(format!("yog-native-record-window-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    std::fs::write(&input, format!(r#"{code}
fn main() {{
    let values: Vec<_>=(0..257).map(|i|YsSample::new(YsCoordinate::new(i,-i),i*3)).collect();
    for count in [-7,0,1,16,128,257,300,i32::MAX] {{
       for skip in [-1,0,1,7,128,300,i32::MAX] {{
          let take=(count.max(0) as usize).min(values.len());
          let k=(skip.max(0) as usize).min(take);
          assert_eq!(YsRecordWindow::ys_Count(&values,count,skip), (take-k) as i32);
          assert_eq!(YsRecordWindow::ys_Any(&values,skip), (skip.max(0) as usize)<values.len());
          let expected=values.iter().skip(skip.max(0) as usize).take(count.max(0) as usize).rev().map(|x|x.ys_Power()).collect::<Vec<_>>();
          let actual=YsRecordWindow::ys_Snapshot(&values,skip,count);
          assert_eq!(actual.iter().map(|x|x.ys_Power()).collect::<Vec<_>>(),expected);
       }}
    }}
    assert_eq!(YsRecordWindow::ys_WideCount(&values),257);
    for i in [0,1,128,256] {{
       assert_eq!(YsRecordWindow::ys_First(&values,i).ys_Power(),(256-i)*3);
       assert_eq!(YsRecordWindow::ys_At(&values,i).ys_Power(),(256-i)*3);
       assert_eq!(YsRecordWindow::ys_Last(&values,i+1).ys_Power(),i*3);
    }}
    assert_eq!(YsRecordWindow::ys_Single(&values,256).ys_Power(),768);
    assert!(std::panic::catch_unwind(||YsRecordWindow::ys_Single(&values,255)).is_err());
    assert!(std::panic::catch_unwind(||YsRecordWindow::ys_Last(&values,0)).is_err());
    assert!(std::panic::catch_unwind(||YsRecordWindow::ys_At(&values,-1)).is_err());
    assert!(std::panic::catch_unwind(||YsRecordWindow::ys_At(&values,257)).is_err());
    let mut snapshot=YsRecordWindow::ys_Snapshot(&values,0,2);
    snapshot[0]=values[4];
    assert_eq!(values[1].ys_Power(),3);
    assert_eq!(YsRecordWindow::ys_Run(),9);
}}
"#)).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let build = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(std::process::Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn record_windows_match_actual_jvm() {
    let Some(result) = support::run(
        &[
            ("Coordinate.ys", COORDINATE),
            ("Sample.ys", SAMPLE),
            ("RecordWindow.ys", WINDOW),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
            var values = new t.SampleScript.Sample[257];
            var list = new dev.yog.script.collections.generic.List<t.SampleScript.Sample>();
            for (int i=0;i<values.length;i++) {
                values[i]=new t.SampleScript.Sample(new t.CoordinateScript.Coordinate(i,-i),i*3);
                list.Add(values[i]);
            }
            for (int count: new int[]{-7,0,1,16,128,257,300,Integer.MAX_VALUE}) {
                for (int skip: new int[]{-1,0,1,7,128,300,Integer.MAX_VALUE}) {
                    int take=Math.min(Math.max(count,0),values.length);
                    int k=Math.min(Math.max(skip,0),take);
                    if (t.RecordWindowScript.RecordWindow.Count(values,count,skip)!=take-k) return "count";
                    if (t.RecordWindowScript.RecordWindow.Any(values,skip)!=(Math.max(skip,0)<values.length)) return "any";
                    var copy=t.RecordWindowScript.RecordWindow.Snapshot(values,skip,count);
                    int start=Math.min(Math.max(skip,0),values.length);
                    int length=Math.min(Math.max(count,0),values.length-start);
                    if (copy.length!=length) return "length";
                    for (int j=0;j<length;j++) if (copy[j]!=values[start+length-1-j]) return "order or copy identity";
                }
            }
            if (t.RecordWindowScript.RecordWindow.WideCount(list)!=257) return "wide count";
            for (int i: new int[]{0,1,128,256}) {
                if(t.RecordWindowScript.RecordWindow.First(list,i)!=values[256-i]) return "first";
                if(t.RecordWindowScript.RecordWindow.At(values,i)!=values[256-i]) return "index";
                if(t.RecordWindowScript.RecordWindow.Last(values,i+1)!=values[i]) return "last";
            }
            if(t.RecordWindowScript.RecordWindow.Single(values,256)!=values[256]) return "single";
            try { t.RecordWindowScript.RecordWindow.Single(values,255); return "single did not fail"; }
            catch(RuntimeException expected) { if(!expected.getMessage().contains("more than one item")) return "single failure"; }
            try { t.RecordWindowScript.RecordWindow.Last(values,0); return "last did not fail"; }
            catch(RuntimeException expected) { if(!expected.getMessage().contains("no items")) return "empty failure"; }
            for(int index:new int[]{-1,257}) {
                try { t.RecordWindowScript.RecordWindow.At(values,index); return "index did not fail"; }
                catch(RuntimeException expected) { if(!expected.getMessage().contains("no items")) return "index failure"; }
            }
            var copy=t.RecordWindowScript.RecordWindow.Snapshot(values,0,2);
            copy[0]=values[4];
            if(values[1].Power()!=3 || t.RecordWindowScript.RecordWindow.Run()!=9) return "detachment";
            return "PASS";
        }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn record_windows_reject_callbacks_equality_and_nonrecord_classes() {
    for text in [
        "using System.Linq; public sealed class Bad { public static i32 Run(in Sample[] values) => values.Where(x => x.Power > 0).Count(); }",
        "using System.Linq; public sealed class Bad { public static bool Run(in Sample[] values, Sample needle) => values.Contains(needle); }",
        "using System.Linq; public sealed class Bad { public static bool Run(in Bad[] values) => values.Any(); }",
        "using System.Linq; public sealed class Bad { public static Sample[] Run(in Sample[] values, i32 count) => values.Take(1 / count).ToArray(); }",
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
