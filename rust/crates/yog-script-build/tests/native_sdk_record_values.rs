//! A canonical SDK value embedded in an authored record stays a Copy carrier.
mod support;
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Anchor.ys",
        r#"public record Anchor(BlockPos Position, u8 Channel) {
        public readonly Anchor Shift(i32 dx) => new Anchor(new BlockPos(Position.X + dx, Position.Y, Position.Z), Channel);
        public BlockPos Location => Position;
    }"#,
    ),
    (
        "Window.ys",
        "public record Window(Anchor Origin, u64 Sequence);",
    ),
    (
        "Geometry.ys",
        r#"mod Geometry {
        public static Window Move(Window window, i32 dx) => new Window(window.Origin.Shift(dx), window.Sequence);
        public static BlockPos Position(Window window) => window.Origin.Location;
        public static bool Same(Window a, Window b) => a == b;
    }"#,
    ),
];

#[test]
fn native_sdk_records_keep_canonical_carrier_and_equality() {
    let project = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(project.requires_sdk());
    let code = project.code;
    assert!(code.contains("f_Position: ::yog_api::BlockPos"), "{code}");
    assert!(!code.contains("Box<") && !code.contains(".clone()"));
    assert!(!code.contains("impl ::std::hash::Hash for YsAnchor"));
    assert!(!code.contains("impl ::std::hash::Hash for YsWindow"));
    let root = std::env::temp_dir().join(format!("yog-sdk-record-values-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    fs::write(root.join("Cargo.toml"),format!("[package]\nname='sdk-record-values-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\n", api.to_string_lossy())).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        root.join("Cargo.lock"),
    )
    .unwrap();
    fs::write(
        root.join("src/main.rs"),
        format!(
            r#"{code}
fn main() {{
    for i in 0..65536i32 {{
        let x = i32::MAX.wrapping_sub(i);
        let pos = ::yog_api::BlockPos::new(x,i32::MIN,-i);
        let input = YsWindow::new(YsAnchor::new(pos,i as u8),u64::MAX-i as u64);
        let moved = ys_Move(input,65536);
        assert_eq!(ys_Position(moved),::yog_api::BlockPos::new(x.wrapping_add(65536),i32::MIN,-i));
        assert_eq!(ys_Position(input), pos);
        assert_eq!(moved.ys_Origin().ys_Channel(), i as u8);
        assert_eq!(moved.ys_Sequence(),u64::MAX-i as u64);
        assert!(ys_Same(input,input));
        assert!(!ys_Same(input,moved));
    }}
}}
"#
        ),
    )
    .unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-event-probe");
    for flags in [&[][..], &["--release"][..]] {
        let r = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            r.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&r.stderr),
            code
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sdk_record_values_match_real_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                int x=Integer.MAX_VALUE-i;
                var pos=new dev.yog.bus.YogTypes.BlockPos(x,Integer.MIN_VALUE,-i);
                var input=new t.WindowScript.Window(new t.AnchorScript.Anchor(pos,(byte)i),-1L-i);
                var moved=t.GeometryScript.Geometry.Move(input,65536);
                var expected=new dev.yog.bus.YogTypes.BlockPos(x+65536,Integer.MIN_VALUE,-i);
                if(!t.GeometryScript.Geometry.Position(moved).equals(expected) || !t.GeometryScript.Geometry.Position(input).equals(pos) || moved.Origin().Channel()!=(byte)i || moved.Sequence()!=-1L-i || !t.GeometryScript.Geometry.Same(input,input) || t.GeometryScript.Geometry.Same(input,moved)) return "mismatch";
            }
            return "PASS";
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn sdk_records_do_not_invent_a_provider_wire_or_hash_contract() {
    let source = || NativeSource {
        name: "Anchor.ys",
        text: SOURCES[0].1,
    };
    for text in [
        r#"mod Bad { [Provide("m:bad")] static i32 Read(Anchor anchor) => anchor.Position.X; }"#,
        r#"mod Bad { [Provide("m:bad")] static Anchor Make(i32 x) => new Anchor(new BlockPos(x, 0, 0), (u8)0); }"#,
        r#"public sealed class Bad { Dictionary<Anchor, i32> Values = new Dictionary<Anchor, i32>(); public void Add(Anchor anchor) { Values.Add(anchor, 1); } }"#,
    ] {
        assert!(
            lower_project(&[
                source(),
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
fn authored_names_do_not_grant_an_sdk_carrier() {
    let sources = [
        NativeSource {
            name: "BlockPos.ys",
            text: "public record BlockPos(i32 X);",
        },
        NativeSource {
            name: "Anchor.ys",
            text: "public record Anchor(BlockPos Position);",
        },
    ];
    // If language name resolution rejects this shadowing, no native output
    // may be produced; if it allows it, the authored value must stay authored.
    if let Ok(result) = lower_project(&sources) {
        assert!(!result.requires_sdk());
        assert!(result.code.contains("f_Position: YsBlockPos"));
        assert!(!result.code.contains("::yog_api::BlockPos"));
    }
}
