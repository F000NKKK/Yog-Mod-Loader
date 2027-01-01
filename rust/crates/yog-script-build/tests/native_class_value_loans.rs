//! Class methods use the same checked inline value loans as value methods.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Seed.ys",
        r#"public readonly struct Seed(i32 value) {
        public i32 Value = value;
        public i32 Visit(Func<i32,i32> map) => map(Value);
    }"#,
    ),
    (
        "Consumer.ys",
        r#"public sealed class Consumer {
        private readonly i32 Read(in Seed value) => value.Value;
        public readonly i32 Run(in Seed seed, i32 offset) {
            return Read(in seed) + seed.Visit(value => value + offset);
        }
    }"#,
    ),
    (
        "Client.ys",
        r#"mod Client {
        public static i32 Run(i32 value) {
            let consumer = new Consumer();
            let seed = new Seed(value);
            return consumer.Run(in seed, 7) + consumer.Run(seed, 9);
        }
    }"#,
    ),
];

#[test]
fn readonly_class_parameters_forward_original_storage() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("v_seed: &YsSeed"), "{code}");
    assert!(code.contains("ys_Read(v_seed)"), "{code}");
    assert!(
        !code.contains("Box<") && !code.contains(".clone()"),
        "{code}"
    );
    let root = std::env::temp_dir().join(format!("yog-class-loans-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let input = root.join("main.rs");
    let exe = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, format!("{code}\nfn main() {{ let c = YsConsumer::new(); for x in -256..256 {{ let seed = YsSeed::new(x); assert_eq!(c.ys_Run(&seed, 7), x * 2 + 7); assert_eq!(ys_Run(x), x * 4 + 16); }} }}")).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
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
        assert!(Command::new(&exe).status().unwrap().success());
    }
    fs::remove_dir_all(root).unwrap();
    if let Some(result) = support::run(
        &SOURCES,
        r#"
        ((java.util.function.Supplier<String>) () -> {
            var c = new t.ConsumerScript.Consumer();
            for(int x=-256;x<256;x++) {
                var seed = new t.SeedScript.Seed(x);
                if(c.Run(seed,7)!=x*2+7 || t.ClientScript.Client.Run(x)!=x*4+16) return "mismatch";
            }
            return "PASS";
        }).get()
    "#,
    ) {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn class_readonly_loans_do_not_grant_mutation() {
    let text = r#"public sealed class Bad {
        public i32 Replace(in Seed seed) {
            seed = new Seed(2);
            return seed.Value;
        }
    }"#;
    assert!(
        lower_project(&[
            NativeSource {
                name: SOURCES[0].0,
                text: SOURCES[0].1
            },
            NativeSource {
                name: "Bad.ys",
                text
            },
        ])
        .is_err()
    );
}
