use std::process::Command;

use yog_script_build::native::lower;

const QUOTE: &str = include_str!("fixtures/FabricationQuote.ys");

#[test]
fn rejects_effectful_and_aliased_programs_before_emitting_any_rust() {
    for source in [
        "mod M { static async i32 F() { return 1; } }",
        "mod M { static i32[] F(i32[] a) { let b = a; return b; } }",
        "mod M { static i32 F(i32 n) { checked { return n + 1; } } }",
        "mod M { static i32 F() => missing; }",
        "mod M { static f64 F() => 3; }",
        "mod Math { static f64 Ceiling(f64 x) => x; }",
    ] {
        assert!(lower("Refusal.ys", source).is_err(), "{source}");
    }
    assert!(lower("Probe.yns", QUOTE).is_err());
}

#[test]
fn compiles_the_unmodified_vlsi_quote_with_rustc_and_matches_reference() {
    let generated = lower("FabricationQuote.ys", QUOTE).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(
        generated
            .exports
            .get("yog-vlsi:fabrication_quote")
            .map(String::as_str),
        Some("ys_Calculate"),
    );

    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let work = std::env::temp_dir().join(format!("yog-native-quote-{}-{run}", std::process::id()));
    std::fs::create_dir(&work).unwrap();
    let overflow = lower(
        "Overflow.ys",
        "mod Arithmetic { static i32 Add(i32 n) => n + 1; }",
    )
    .unwrap();
    let source = work.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            "{}\n{}\n{}",
            generated.code,
            overflow.code,
            include_str!("fixtures/native_quote_driver.txt")
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "generated Rust rejected:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let result = Command::new(&exe).output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            "4096 reference cases plus rejects"
        );
    }
    std::fs::remove_dir_all(&work).unwrap();
}

#[test]
fn native_for_continue_executes_step_and_nested_loop_control_is_local() {
    let source = r#"mod Loops {
        static i32 Run(i32 n) {
            let mut total = 0;
            for (let mut i = 0; i < n; i += 1) {
                if (i == 1) { continue; }
                let mut j = 0;
                while (j < 4) {
                    j += 1;
                    if (j == 1) { continue; }
                    if (j == 3) { break; }
                    total += j;
                }
                if (i == 3) { break; }
                total += i;
            }
            return total;
        }
    }"#;
    let generated = lower("Loops.ys", source).unwrap();
    let dir = std::env::temp_dir().join(format!("yog-native-loops-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let input = dir.join("loop.rs");
    std::fs::write(
        &input,
        format!(
            "{}\nfn main() {{ assert_eq!(ys_Run(5), 8); assert_eq!(ys_Run(0), 0); }}",
            generated.code
        ),
    )
    .unwrap();
    let exe = dir.join(format!("loop{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let build = Command::new(rustc)
        .args(["--edition=2024", "-D", "warnings"])
        .arg(&input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(Command::new(&exe).status().unwrap().success());
    std::fs::remove_dir_all(dir).unwrap();
}
