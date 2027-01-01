//! Generated static declarations are checked without emitting their runtime classes.
mod support;
use std::{collections::BTreeMap, fs, process::Command};
use yog_script_build::native::{NativeSource, ProjectImports};

const RESOURCES: &str = r#"
public static class Res {
    public static class Palette {
        public const u32 Head = 0xFF2E5E8C;
        public const i64 Minimum = -9223372036854775808i64;
        public const u64 Maximum = 18446744073709551615u64;
        public const f32 Zero = -0.0f32;
        public const f64 Scale = 0.125;
        public const bool Enabled = true;
        public const string Id = "yog-vlsi:тест/😀";
        public static i32 Dynamic => 7;
    }
    public static class Other {
        public const u32 Head = 0xFF6B3232;
    }
}
"#;
const SOURCE: &str = r#"
public sealed class Consumer {
    public static u32 Color(bool awake) => awake ? Res.Palette.Head : Res.Other.Head;
    public static bool Check() => Res.Palette.Minimum == -9223372036854775808i64 &&
        Res.Palette.Maximum == 18446744073709551615u64 &&
        Res.Palette.Scale == 0.125 && Res.Palette.Enabled &&
        Res.Palette.Id.Length == 16;
    public static f32 Zero() => Res.Palette.Zero;
}
"#;

fn lower(
    text: &str,
    resources: &str,
) -> Result<yog_script_build::native::RustSource, Vec<yog_data::Diagnostic>> {
    ProjectImports::default().lower_with_declarations(
        &[NativeSource {
            name: "Consumer.ys",
            text,
        }],
        &BTreeMap::from([("obj/generated/res.g.ys".into(), resources.into())]),
    )
}

#[test]
fn literal_static_declarations_use_exact_checked_values_on_both_backends() {
    let output = lower(SOURCE, RESOURCES).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        output.fragments().map(|(name, _)| name).collect::<Vec<_>>(),
        ["Consumer.ys"]
    );
    let code = output.code;
    assert!(
        !code.contains("YsRes") && !code.contains("YsPalette") && !code.contains("String::from"),
        "{code}"
    );
    let directory =
        std::env::temp_dir().join(format!("yog-declaration-constants-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.rs");
    fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    assert_eq!(YsConsumer::ys_Color(true), 0xFF2E5E8C);
    assert_eq!(YsConsumer::ys_Color(false), 0xFF6B3232);
    assert!(YsConsumer::ys_Check());
    assert_eq!(YsConsumer::ys_Zero().to_bits(), 0x80000000);
}}
"#
        ),
    )
    .unwrap();
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let out = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &[("Res.ys", RESOURCES), ("Consumer.ys", SOURCE)],
        r#"t.ConsumerScript.Consumer.Color(true) == 0xFF2E5E8CL &&
        t.ConsumerScript.Consumer.Color(false) == 0xFF6B3232L &&
        t.ConsumerScript.Consumer.Check() &&
        Float.floatToRawIntBits(t.ConsumerScript.Consumer.Zero()) == 0x80000000 ? "PASS" : "FAIL""#,
    ) {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn runtime_members_are_not_fabricated_and_new_values_are_not_stale() {
    assert!(
        lower(
            "public sealed class Consumer { public static i32 Read() => Res.Palette.Dynamic; }",
            RESOURCES
        )
        .is_err()
    );
    let source = "public sealed class Consumer { public static u32 Read() => Res.Palette.Head; }";
    let old = lower(source, RESOURCES).unwrap().code;
    let new = lower(source, &RESOURCES.replace("0xFF2E5E8C", "0xFFEEDDCC"))
        .unwrap()
        .code;
    assert_ne!(old, new);
    assert!(
        lower(
            "public sealed class Consumer { public static u32 Read() => Res.Palette.Missing; }",
            RESOURCES
        )
        .is_err()
    );
}
