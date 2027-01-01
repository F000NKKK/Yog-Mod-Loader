//! A class constructor accepts an exact checked inline value without extra ownership.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Position.ys",
        r#"public readonly struct Position(i32 x, i32 y) {
        public i32 X = x;
        public i32 Y = y;
    }"#,
    ),
    (
        "Entry.ys",
        r#"public sealed class Entry {
        private readonly Position _position;
        public Entry(Position position) { _position = position; }
        public Position Location => _position;
    }"#,
    ),
    (
        "Factory.ys",
        r#"public sealed class Factory {
        public readonly i32 Run(Position position) {
            let item = new Entry(position);
            let restored = item.Location;
            let fresh = new Entry(new Position(restored.X, restored.Y));
            return fresh.Location.X + fresh.Location.Y;
        }
    }"#,
    ),
];

#[test]
fn exact_authored_value_constructor_matches_jvm() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        !code.contains(".clone()") && !code.contains("Box<"),
        "{code}"
    );
    let directory =
        std::env::temp_dir().join(format!("yog-class-struct-ctor-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    let factory = YsFactory::new();
    for x in -16..16 {{
        for y in -16..16 {{
            assert_eq!(factory.ys_Run(YsPosition::new(x,y)),x+y);
        }}
    }}
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let result = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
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
    std::fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &SOURCES,
        r#"((java.util.function.Supplier<String>) () -> {
        var factory = new t.FactoryScript.Factory();
        for(int x=-16;x<16;x++) for(int y=-16;y<16;y++)
            if(factory.Run(new t.PositionScript.Position(x,y))!=x+y) return "mismatch";
        return "PASS";
    }).get()"#,
    ) {
        assert_eq!(result, "PASS");
    }
}
