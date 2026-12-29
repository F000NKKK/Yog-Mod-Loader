//! Direct callbacks carry checked immutable record values across the host boundary.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const POSITION: &str = "public record Position(i64 Full, i64 Untimed);";
const FRAME: &str = "public record Frame(Position State, i32 Tick);";
const READER: &str = r#"
public sealed class Reader {
    public readonly Frame Read(Func<i32,Frame> capture, i32 tick) => capture(tick);
    public readonly i64 Measure(Func<Frame> capture) {
        let frame = capture.Invoke();
        return frame.State.Full ^ frame.State.Untimed;
    }
}
"#;
const FORWARD: &str = r#"
public sealed class Forward {
    private readonly Reader _reader;
    public Forward() { _reader = new Reader(); }
    public readonly i64 Read(Func<Frame> capture) {
        return _reader.Measure(capture) ^ _reader.Measure(capture);
    }
}
"#;
const MODULE: &str = r#"
mod RecordHost {
    public static i64 Read(Func<Frame> capture) {
        let frame = capture();
        return frame.State.Full;
    }
}
"#;

fn sources() -> [(&'static str, &'static str); 5] {
    [
        ("Position.ys", POSITION),
        ("Frame.ys", FRAME),
        ("Reader.ys", READER),
        ("Forward.ys", FORWARD),
        ("RecordHost.ys", MODULE),
    ]
}

#[test]
fn native_record_callbacks_are_exact_copy_values() {
    let code = lower_project(&sources().map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("FnMut(i32) -> YsFrame"));
    assert!(code.contains("FnMut() -> YsFrame"));
    assert!(!code.contains("Box<") && !code.contains(".clone()"));
    let directory = std::env::temp_dir().join(format!(
        "yog-native-callback-records-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let reader = YsReader::new();
    let forward = YsForward::new();
    let mut calls = 0i64;
    for tick in 0..65536 {{
        let full = i64::MIN | i64::from(tick);
        let value = YsFrame::new(YsPosition::new(full, !full), tick);
        let direct = reader.ys_Read(|arg| {{ assert_eq!(arg,tick); value }}, tick);
        assert_eq!(direct.ys_State().ys_Full(),full);
        assert_eq!(direct.ys_State().ys_Untimed(),!full);
        assert_eq!(direct.ys_Tick(),tick);
        assert_eq!(reader.ys_Measure(|| value), -1);
        assert_eq!(ys_Read(|| value),full);
        let actual = forward.ys_Read(|| {{
            calls += 1;
            YsFrame::new(YsPosition::new(calls,0),tick)
        }});
        assert_eq!(actual,(calls-1)^calls);
    }}
    assert_eq!(calls,131072);
}}
"#
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&executable).status().unwrap().success());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn record_callback_fixture_matches_real_jvm() {
    let Some(result) = support::run(
        &sources(),
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var reader=new t.ReaderScript.Reader();
            var forward=new t.ForwardScript.Forward();
            long[] calls={0};
            for (int tick=0;tick<65536;tick++) {
                final int current=tick;
                long full=Long.MIN_VALUE|tick;
                var value=new t.FrameScript.Frame(new t.PositionScript.Position(full,~full),tick);
                var direct=reader.Read(arg -> {
                    if(arg!=current) throw new AssertionError("tick");
                    return value;
                },tick);
                if(direct.State().Full()!=full || direct.State().Untimed()!=~full || direct.Tick()!=tick) return "value";
                if(reader.Measure(() -> value)!=-1) return "measure";
                if(t.RecordHostScript.RecordHost.Read(() -> value)!=full) return "module";
                long result=forward.Read(() -> new t.FrameScript.Frame(new t.PositionScript.Position(++calls[0],0),current));
                if(result!=((calls[0]-1)^calls[0])) return "forward";
            }
            return calls[0]==131072 ? "PASS" : "calls";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn unproven_callback_record_contracts_remain_rejected() {
    for source in [
        "public sealed class Bad { public readonly void Send(Action<Frame> callback) {} }",
        "public sealed class Bad { public readonly void Send(Func<Frame[]> callback) {} }",
        "public sealed class Bad { public readonly void Send(Func<List<Frame>> callback) {} }",
        "public sealed class Bad { public readonly void Send(Func<Reader> callback) {} }",
        "public sealed class Bad { public readonly void Send(Func<Frame> callback) { let other = callback; } }",
        "mod Bad { [Provide(\"bad:frame\")] public static i32 Send(Func<Frame> callback) { callback(); return 1; } }",
    ] {
        let mut files = sources()
            .map(|(name, text)| NativeSource { name, text })
            .to_vec();
        files.push(NativeSource {
            name: "Bad.ys",
            text: source,
        });
        assert!(lower_project(&files).is_err(), "{source}");
    }
}
