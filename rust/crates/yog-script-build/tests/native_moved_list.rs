//! Concrete collection storage is transferred, not copied into a new owner.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Entry.ys",
        r#"public sealed class Entry {
        private i32 _value;
        public Entry(i32 value) { _value = value; }
        public readonly i32 Read() => _value;
        public void Set(i32 value) { _value = value; }
    }"#,
    ),
    (
        "Panel.ys",
        r#"public sealed class Panel {
        private readonly List<Entry> _entries;
        public Panel(move List<Entry> entries) { _entries = move entries; }
        public readonly i32 Count() => _entries.Count;
        public readonly i32 First() => _entries[0].Read();
        public readonly i32 Sum() {
            let mut sum = 0;
            foreach (let entry in _entries) { sum += entry.Read(); }
            return sum;
        }
        private readonly i32 SumBorrowed(in List<Entry> entries) {
            let mut sum = 0;
            foreach (let entry in entries) { sum += entry.Read(); }
            return sum;
        }
        public readonly i32 SumThrough() => SumBorrowed(in _entries);
    }"#,
    ),
    (
        "Factory.ys",
        r#"public sealed class Factory {
        public readonly i32 Count(move List<Entry> entries) {
            let item = new Panel(move entries);
            return item.Count();
        }
        public readonly i32 Run(i32 count) {
            let mut entries = new List<Entry>();
            for (let mut i = 0; i < count; i += 1) {
                let item = new Entry(i);
                entries.Add(move item);
            }
            return Count(move entries);
        }
    }"#,
    ),
];

#[test]
fn moves_original_collection_buffer() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        !code.contains(".clone()") && !code.contains("Box<"),
        "{code}"
    );
    let directory = std::env::temp_dir().join(format!("yog-owned-list-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.rs");
    std::fs::write(
        &source,
        format!(
            r#"{code}
fn main() {{
    let factory = YsFactory::new();
    let entries: Vec<_> = (0..256).map(YsEntry::new).collect();
    let ptr = entries.as_ptr();
    let panel = YsPanel::new(entries);
    assert_eq!(panel.f__entries.as_ptr(),ptr);
    assert_eq!(panel.ys_Count(),256);
    assert_eq!(panel.ys_First(),0);
    assert_eq!(panel.ys_Sum(),32640);
    assert_eq!(panel.ys_SumThrough(),32640);
    assert_eq!(factory.ys_Run(256),256);
    assert_eq!(factory.ys_Run(0),0);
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
            var entries = new dev.yog.script.collections.generic.List<t.EntryScript.Entry>();
            for(int i=0;i<256;i++) entries.Add(new t.EntryScript.Entry(i));
            var panel = new t.PanelScript.Panel(entries);
            if(panel.Sum()!=32640 || panel.SumThrough()!=32640) return "sum";
            return Integer.toString(new t.FactoryScript.Factory().Run(256));
        }).get()"#,
    ) {
        assert_eq!(result, "256");
    }
}
#[test]
fn rejects_borrowed_or_repeated_move() {
    for source in [
        "public sealed class Bad { public i32 Run(in List<Entry> entries) { let panel = new Panel(move entries); return panel.Count(); } }",
        "public sealed class Bad { public i32 Run(move List<Entry> entries) { let a = new Panel(move entries); let b = new Panel(move entries); return a.Count() + b.Count(); } }",
        "public sealed class Bad { public i32 Run(move List<Entry> entries) { let a = new Panel(move entries); return entries.Count + a.Count(); } }",
    ] {
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: SOURCES[1].0,
                    text: SOURCES[1].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                },
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn readonly_field_iteration_does_not_create_mutable_or_escaping_aliases() {
    for statement in ["entry.Set(1);", "let alias = entry;", "_entries.Clear();"] {
        let source = format!(
            r#"public sealed class Panel {{
            private readonly List<Entry> _entries;
            public Panel(move List<Entry> entries) {{ _entries = move entries; }}
            public readonly void Bad() {{ foreach (let entry in _entries) {{ {statement} }} }}
        }}"#
        );
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: "Panel.ys",
                    text: &source
                },
            ])
            .is_err(),
            "{statement}"
        );
    }
}
