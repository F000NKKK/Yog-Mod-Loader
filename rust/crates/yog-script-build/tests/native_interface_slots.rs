//! Native trait views must share one authored instance and its mutable state.
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

#[test]
fn three_checked_interface_slots_share_one_native_instance() {
    let source = [
        NativeSource {
            name: "IA.ys",
            text: "public interface IA { readonly i32 Count(); i32 Read(i32 arg); i64 Read(i64 arg); }",
        },
        NativeSource {
            name: "IB.ys",
            text: "public interface IB { i32 Read(i32 arg); }",
        },
        NativeSource {
            name: "IC.ys",
            text: "public interface IC { i32 Read(i32 arg); }",
        },
        NativeSource {
            name: "Reader.ys",
            text: "public sealed class Reader { public static i32 FromA(ref IA a) => a.Read(10); public static i32 FromB(ref IB b) => b.Read(10); public static i64 Wide(ref IA a) => a.Read((i64)100); public static i32 Count(in IA a) => a.Count(); }",
        },
        NativeSource {
            name: "Sample.ys",
            text: r#"
            public sealed class Sample : IC, IA, IB {
                private i32 _calls = 0;
                readonly i32 IA.Count() => _calls;
                i64 IA.Read(i64 arg) { _calls += 4; return arg + _calls; }
                i32 IA.Read(i32 arg) { _calls += 1; return arg + _calls; }
                i32 IB.Read(i32 arg) { _calls += 2; return arg + _calls; }
                public i32 Read(i32 arg) { _calls += 3; return arg + _calls; }
            }
        "#,
        },
    ];
    let generated = lower_project(&source).unwrap_or_else(|e| panic!("{e:#?}"));
    let work = std::env::temp_dir().join(format!("yog-native-interface-{}", std::process::id()));
    fs::create_dir_all(&work).unwrap();
    let input = work.join("probe.rs");
    fs::write(
        &input,
        format!(
            "{}\n{}",
            generated.code,
            r#"
        fn main() {
            let mut sample = YsSample::new();
            assert_eq!(YsReader::ys_FromA(&mut sample), 11);
            assert_eq!(YsReader::ys_FromB(&mut sample), 13);
            let c: &mut dyn YsIC = &mut sample;
            assert_eq!(c.ys_Read(10), 16);
            assert_eq!(sample.ys_Read(10), 19);
            assert_eq!(YsReader::ys_Wide(&mut sample), 113);
            assert_eq!(YsReader::ys_Count(&sample), 13);
        }
    "#
        ),
    )
    .unwrap();
    let exe = work.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for args in [&[][..], &["-O"][..]] {
        let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-D", "warnings"])
            .args(args)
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
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn native_interface_loans_cannot_escape_or_mutate_a_readonly_view() {
    let contract = NativeSource {
        name: "IA.ys",
        text: "public interface IA { i32 Change(); }",
    };
    for text in [
        "public sealed class Reader { public static i32 Bad(in IA a) => a.Change(); }",
        "public sealed class Reader { public static IA Bad(ref IA a) => a; }",
        "public sealed class Reader { public static i32 Bad(IA a) => a.Change(); }",
    ] {
        let reader = NativeSource {
            name: "Reader.ys",
            text,
        };
        assert!(lower_project(&[contract, reader]).is_err(), "{text}");
    }
}
