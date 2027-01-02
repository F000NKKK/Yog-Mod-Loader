//! An owned collection can be exposed through its readonly contract.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Entry.ys",
        r#"public sealed class Entry {
        private i32 _value;
        public Entry(i32 value) { _value = value; }
        public i32 Value => _value;
        public void Set(i32 value) { _value = value; }
    }"#,
    ),
    (
        "Owner.ys",
        r#"public sealed class Owner {
        private readonly List<Entry> _entries;
        public Owner(move List<Entry> entries) { _entries = move entries; }
        public IReadOnlyList<Entry> Entries => _entries;
        private readonly i32 Read(in IReadOnlyList<Entry> entries) => entries.Count;
        public readonly i32 Total() => Read(in Entries);
        public readonly i32 Count() => Entries.Count;
        public readonly i32 First() { let item = Entries[0]; return item.Value; }
        public readonly i32 Sum() { let mut sum = 0; foreach (let item in Entries) { sum += item.Value; } return sum; }
    }"#,
    ),
    (
        "Reader.ys",
        r#"public sealed class Reader {
        private readonly i32 Read(in IReadOnlyList<Entry> entries) => entries.Count;
        public readonly i32 Count(in Owner owner) => Read(in owner.Entries);
        public readonly i32 First(in Owner owner) => owner.Entries[0].Value;
    }"#,
    ),
];

#[test]
fn readonly_property_borrows_original_list() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(
        code.contains("fn ys_Entries(&self) -> &[YsEntry]"),
        "{code}"
    );
    assert!(!code.contains(".clone()"), "{code}");
}

#[test]
fn readonly_projection_preserves_identity_and_ownership_in_both_backends() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    let directory =
        std::env::temp_dir().join(format!("yog-readonly-property-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let reader = YsReader::new();
    let empty = YsOwner::new(Vec::new());
    assert_eq!(empty.ys_Sum(), 0);
    for count in 1..=128 {{
        let entries: Vec<_> = (0..count).map(YsEntry::new).collect();
        let pointer = entries.as_ptr();
        let owner = YsOwner::new(entries);
        assert_eq!(pointer, owner.ys_Entries().as_ptr());
        assert_eq!(owner.ys_Count(), count);
        assert_eq!(owner.ys_Total(), count);
        assert_eq!(reader.ys_Count(&owner), count);
        assert_eq!(owner.ys_First(), 0);
        assert_eq!(reader.ys_First(&owner), 0);
        assert_eq!(owner.ys_Sum(), count*(count-1)/2);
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
        assert!(std::process::Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &SOURCES,
        r#"((java.util.function.Supplier<String>) () -> {
        var reader = new t.ReaderScript.Reader();
        for(int count=1; count<=128; count++) {
            var entries = new dev.yog.script.collections.generic.List<t.EntryScript.Entry>();
            for(int i=0;i<count;i++) entries.Add(new t.EntryScript.Entry(i));
            var owner = new t.OwnerScript.Owner(entries);
            if(owner.Entries().get_Item(0)!=entries.get_Item(0)) return "identity";
            if(owner.Count()!=count || owner.Total()!=count || reader.Count(owner)!=count) return "count";
            if(owner.First()!=0 || reader.First(owner)!=0 || owner.Sum()!=count*(count-1)/2) return "sum";
        }
        return "PASS";
    }).get()"#,
    ) {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn readonly_projection_does_not_grant_mutable_or_owning_access() {
    for body in [
        "public void Bad(in Owner owner) { owner.Entries[0].Set(1); }",
        "public void Bad(in Owner owner) { let item = owner.Entries[0]; item.Set(1); }",
        "public Entry Bad(in Owner owner) => owner.Entries[0];",
        "public void Bad(in Owner owner) { foreach (let item in owner.Entries) { item.Set(1); } }",
        "public void Bad(in Owner owner) { let item = owner.Entries[0]; let mut list = new List<Entry>(); list.Add(move item); }",
    ] {
        let text = format!("public sealed class Bad {{ {body} }}");
        let mut sources = SOURCES
            .map(|(name, text)| NativeSource { name, text })
            .to_vec();
        sources.push(NativeSource {
            name: "Bad.ys",
            text: &text,
        });
        assert!(lower_project(&sources).is_err(), "{body}");
    }
}

#[test]
fn readonly_projection_requires_exact_readonly_backing_storage() {
    for class in [
        "private List<Entry> _entries; public Bad(move List<Entry> entries) { _entries = move entries; } public IReadOnlyList<Entry> Entries => _entries;",
        "public IReadOnlyList<Entry> Entries => new List<Entry>();",
        "private readonly List<Entry> _entries; public Bad(move List<Entry> entries) { _entries = move entries; } public IReadOnlyList<Entry> Entries { get { return _entries; } }",
    ] {
        let text = format!("public sealed class Bad {{ {class} }}");
        assert!(
            lower_project(&[
                NativeSource {
                    name: SOURCES[0].0,
                    text: SOURCES[0].1
                },
                NativeSource {
                    name: "Bad.ys",
                    text: &text
                }
            ])
            .is_err(),
            "{class}"
        );
    }
}
