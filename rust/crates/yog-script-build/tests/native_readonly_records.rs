//! Native stateless methods borrow immutable Copy values from callers.
mod support;
use std::{fs, path::Path, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Window.ys",
        "public record Window(BlockPos Origin, u64 Sequence);",
    ),
    (
        "Geometry.ys",
        r#"mod Geometry {
            private static i32 X(in BlockPos point) => point.X;
            public static i32 Read(in Window window) => X(window.Origin);
            public static Window Snapshot(in Window window) => window;
            public static i32 ReadBlock(in BlockPos point) => X(in point);
        }"#,
    ),
    (
        "Client.ys",
        r#"mod Client {
            public static i32 Forward(in Window window) => Geometry.Read(in window);
            public static i32 Implicit(in Window window) => Geometry.Read(window);
            public static Window Copy(in Window window) => Geometry.Snapshot(window);
            public static i32 Temporary(i32 x) => Geometry.ReadBlock(new BlockPos(x, 0, 0));
        }"#,
    ),
];

#[test]
fn readonly_values_forward_without_reference_escape() {
    let output = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"));
    let code = output.code;
    assert!(code.contains("v_window: &YsWindow"), "{code}");
    assert!(code.contains("v_point: &::yog_api::BlockPos"), "{code}");
    assert!(code.contains("ys_Read(v_window)"), "{code}");
    assert!(!code.contains("Box<") && !code.contains(".clone()"));
    let root = std::env::temp_dir().join(format!("yog-readonly-records-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let api = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yog-api")
        .canonicalize()
        .unwrap();
    fs::write(root.join("Cargo.toml"), format!("[package]\nname='readonly-record-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\n", api.to_string_lossy())).unwrap();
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
        let pos = ::yog_api::BlockPos::new(x, i32::MIN, -i);
        let input = YsWindow::new(pos, u64::MAX-i as u64);
        assert_eq!(ys_Forward(&input), x);
        assert_eq!(ys_Implicit(&input), x);
        assert_eq!(ys_Temporary(x), x);
        let copy = ys_Copy(&input);
        assert!(copy == input);
        assert_eq!(copy.ys_Origin(), pos);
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
        let result = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .args(["run", "--quiet"])
            .args(flags)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn same_readonly_value_contract_on_actual_jvm() {
    let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            for(int i=0;i<65536;i++) {
                int x=Integer.MAX_VALUE-i;
                var pos=new dev.yog.bus.YogTypes.BlockPos(x,Integer.MIN_VALUE,-i);
                var input=new t.WindowScript.Window(pos,-1L-i);
                if (t.ClientScript.Client.Forward(input)!=x ||
                    t.ClientScript.Client.Implicit(input)!=x ||
                    t.ClientScript.Client.Temporary(x)!=x ||
                    !t.ClientScript.Client.Copy(input).equals(input)) return "mismatch";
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
fn readonly_loans_do_not_grant_mutation_or_wire_layout() {
    for text in [
        r#"mod Bad { public static i32 Set(in Window window) { window = new Window(new BlockPos(0,0,0), (u64)0); return window.Origin.X; } }"#,
        r#"mod Bad { [Provide("m:bad")] static i32 Read(in Window window) => window.Origin.X; }"#,
        r#"mod Bad { static i32 Read(ref Window window) => window.Origin.X; }"#,
        r#"mod Bad { static i32 Read(in i32 x) => x; }"#,
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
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
