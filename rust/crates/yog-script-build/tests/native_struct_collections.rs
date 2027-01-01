//! The same inline values occupy contiguous native collections and detach on
//! reads and snapshots, as on the JVM.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 6] = [
    (
        "Point.ys",
        "public struct Point(i32 x, i32 y) { public i32 X = x; public i32 Y = y; }",
    ),
    (
        "Frame.ys",
        r#"public struct Frame(Point p, i32 power) {
    public Point Pos = p;
    public i32 Power = power;
    public readonly Frame? Maybe(bool enabled) { if (enabled) { return this; } return null; }
    public static Frame Choose(Frame? value, Frame fallback) => value ?? fallback;
}"#,
    ),
    (
        "FrameFunctions.ys",
        r#"mod FrameFunctions {
    public static Frame? PassThrough(Frame? value) => value;
    public static Frame? Wrap(Frame value) => value;
}"#,
    ),
    (
        "FrameBuffer.ys",
        r#"
using System.Collections.Generic;
public sealed class FrameBuffer {
    private List<Frame> _frames = new List<Frame>();
    public FrameBuffer() {}
    public void Add(Frame frame) { _frames.Add(frame); }
    public void Append(in Frame[] source) { _frames.AddRange(in source); }
    public readonly Frame[] Snapshot() => _frames.ToArray();
    public readonly i32 Sum() => SumView(in _frames);
    private static i32 SumView(in IReadOnlyList<Frame> frames) {
        let mut total = 0;
        foreach (let frame in frames) { total += frame.Pos.X; }
        return total;
    }
    public static i32 Verify(i32 seed) {
        let mut buffer = new FrameBuffer();
        let mut value = new Frame(new Point(seed, 7), 3);
        buffer.Add(value);
        value.Pos.X += 11;
        let first = buffer.Snapshot();
        first[0] = value;
        buffer.Append(in first);
        let detached = buffer.Snapshot();
        detached[1] = new Frame(new Point(42, 0), 0);
        return buffer.Sum() - seed - seed;
    }
}
"#,
    ),
    (
        "FrameRegistry.ys",
        r#"
using System.Collections.Generic;
public sealed class FrameRegistry {
    private Dictionary<i32, Frame> _frames = new Dictionary<i32, Frame>();
    public FrameRegistry() {}
    public void Add(i32 key, Frame frame) { _frames.Add(key, frame); }
    public void Replace(i32 key, Frame frame) { _frames[key] = frame; }
    public readonly Frame? Lookup(i32 key) => _frames.TryGetValue(key);
    public static Frame Resolve(Frame? found, Frame fallback) => Frame.Choose(found, fallback);
    public readonly i32 Read(i32 key, i32 fallback) {
        let found = FrameFunctions.PassThrough(Lookup(key));
        if (found != null) {
            let mut duplicate = Resolve(FrameFunctions.Wrap(found), new Frame(new Point(fallback, 0), 0));
            duplicate.Pos.X += 9;
            return duplicate.Pos.X;
        }
        let alternate = new Frame(new Point(fallback, 0), 0);
        return Resolve(alternate.Maybe(false), alternate).Pos.X;
    }
    public static i32 Verify(i32 seed) {
        let mut registry = new FrameRegistry();
        let mut frame = new Frame(new Point(seed, 7), 3);
        registry.Add(1, frame);
        frame.Pos.X += 11;
        if (registry.Read(1, 123) - seed != 9) { return -1; }
        registry.Replace(1, frame);
        if (registry.Read(1, 123) - seed != 20) { return -2; }
        if (registry.Read(2, 123) != 123) { return -3; }
        let unknown = new Frame(new Point(123, 0), 0);
        let mut detached = Resolve(frame.Maybe(true), unknown);
        detached.Pos.X += 17;
        if (frame.Pos.X - seed != 11 || detached.Pos.X - seed != 28) { return -4; }
        if (Resolve(null, unknown).Pos.X != 123) { return -5; }
        return registry.Read(1, 123) - seed;
    }
}
"#,
    ),
    (
        "Example.ys",
        r#"
using System.Collections.Generic;
mod Example {
    public static i32 Run(i32 seed) {
        let mut frame = new Frame(new Point(seed, 7), 3);
        let mut list = new List<Frame>();
        list.Add(frame);
        frame.Pos.X += 11;
        let mut duplicate = list[0];
        duplicate.Pos.X += 5;
        if (list[0].Pos.X != seed) { return -1; }
        list.Insert(0, duplicate);
        list[1] = frame;
        let snapshot = list.ToArray();
        let mut read = snapshot[0];
        read.Pos.X += 2;
        snapshot[0] = read;
        if (list[0].Pos.X - seed != 5) { return -2; }
        list.RemoveAt(0);
        return snapshot[0].Pos.X - seed + list[0].Pos.X - seed + list.Count;
    }
}
"#,
    ),
];

#[test]
fn struct_collection_snapshots_compile_and_execute() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("Vec::<YsFrame>::new()"), "{code}");
    assert!(code.contains("HashMap<i32, YsFrame>"), "{code}");
    assert!(!code.contains("Box<"), "{code}");
    let work = std::env::temp_dir().join(format!(
        "yog-native-struct-collections-{}",
        std::process::id()
    ));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(::std::mem::size_of::<YsFrame>(), 12);
    for i in 0..65536i32 {{
        assert_eq!(ys_Run(i32::MAX.wrapping_sub(i)), 19);
        assert_eq!(YsFrameBuffer::ys_Verify(i32::MAX.wrapping_sub(i)), 11);
        assert_eq!(YsFrameRegistry::ys_Verify(i32::MAX.wrapping_sub(i)), 20);
    }}
}}"#
        ),
    )
    .unwrap();
    let out = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(Command::new(&out).status().unwrap().success());
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn struct_collection_snapshots_match_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"((java.util.function.Supplier<String>) () -> {
        for (int i=0;i<65536;i++) {
            if(t.ExampleScript.Example.Run(Integer.MAX_VALUE-i)!=19) return "mismatch at " + i;
            if(t.FrameBufferScript.FrameBuffer.Verify(Integer.MAX_VALUE-i)!=11) return "buffer mismatch at " + i;
            if(t.FrameRegistryScript.FrameRegistry.Verify(Integer.MAX_VALUE-i)!=20) return "registry mismatch at " + i;
        }
        return "PASS";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn struct_collection_storage_does_not_grant_equality_or_mutable_loans() {
    for body in [
        "public static bool Test() { let mut values = new List<Frame>(); return values.Contains(new Frame(new Point(1,2),3)); }",
        "public static void Test() { let mut values = new List<Frame>(); values.Add(new Frame(new Point(1,2),3)); values[0].Pos.X = 9; }",
        "public static void Test(in Frame[] values, Frame replacement) { values[0] = replacement; }",
        "public static void Test() { let mut values = new Dictionary<Frame, i32>(); values.Add(new Frame(new Point(1,2),3), 9); }",
        "public static bool Test() { let mut values = new Dictionary<i32, Frame>(); return values.ContainsValue(new Frame(new Point(1,2),3)); }",
    ] {
        let source = format!("using System.Collections.Generic; mod Refuse {{ {body} }}");
        let sources = [
            NativeSource {
                name: SOURCES[0].0,
                text: SOURCES[0].1,
            },
            NativeSource {
                name: SOURCES[1].0,
                text: SOURCES[1].1,
            },
            NativeSource {
                name: "Refuse.ys",
                text: &source,
            },
        ];
        assert!(lower_project(&sources).is_err(), "{body}");
    }
}
