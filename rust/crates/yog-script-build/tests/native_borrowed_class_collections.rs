//! A readonly indexed collection borrows the original sealed instances.
mod support;
use std::{fs, process::Command};
use yog_script_build::native::{NativeSource, lower_project};

const SOURCES: [(&str, &str); 3] = [
    (
        "Entry.ys",
        r#"public sealed class Entry {
        private i32 _value;
        public Entry(i32 value) { _value = value; }
        public i32 Value => _value;
        public readonly i32 Read() => _value;
        public void Set(i32 value) { _value = value; }
    }"#,
    ),
    (
        "Reader.ys",
        r#"public sealed class Reader {
        private readonly i32 Read(in Entry item) => item.Value;
        public readonly i32 Sum(in List<Entry> items) {
            let mut sum = 0;
            for (let mut i = 0; i < items.Count; i += 1) {
                let item = items[i];
                sum += item.Read() + Read(in item);
            }
            return sum;
        }
        public readonly i32 SumEach(in IReadOnlyList<Entry> items) {
            let mut sum = 0;
            foreach (let item in items) {
                sum += item.Read() + Read(in item);
            }
            return sum;
        }
        public readonly i32 First(in IReadOnlyList<Entry> items) {
            let item = items[0];
            return item.Value;
        }
        public readonly i32 At(in Entry[] items, i32 index) {
            let mut selected = index;
            let item: Entry = items[selected];
            selected += 1;
            return item.Read() + selected - index - 1;
        }
    }"#,
    ),
    (
        "Owner.ys",
        r#"public sealed class Owner {
        private Reader _reader = new Reader();
        public i32 Run(i32 count) {
            let mut items = new List<Entry>();
            for (let mut i = 0; i < count; i += 1) {
                let item = new Entry(i);
                items.Add(move item);
            }
            return _reader.Sum(in items);
        }
    }"#,
    ),
];

#[test]
fn original_instances_are_read_in_place() {
    let code = lower_project(&SOURCES.map(|(name, text)| NativeSource { name, text }))
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("v_items: &[YsEntry]"), "{code}");
    assert!(code.contains("let v_item: &YsEntry"), "{code}");
    assert!(
        !code.contains(".clone()") && !code.contains("Box<"),
        "{code}"
    );
    let directory = std::env::temp_dir().join(format!(
        "yog-borrowed-object-collection-{}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let reader = YsReader::new();
    let mut owner = YsOwner::new();
    assert_eq!(owner.ys_Run(256),65280);
    assert_eq!(owner.ys_Run(0),0);
    let mut entries: Vec<_> = (0..256).map(YsEntry::new).collect();
    assert_eq!(reader.ys_Sum(&entries), 65280);
    entries[127].ys_Set(-100);
    assert_eq!(reader.ys_At(&entries,127), -100);
    assert_eq!(reader.ys_At(&entries,255), 255);
    assert_eq!(reader.ys_First(&entries), 0);
    assert_eq!(reader.ys_Sum(&entries), 64826);
    assert_eq!(reader.ys_SumEach(&entries),64826);
    assert_eq!(reader.ys_Sum(&[]), 0);
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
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
    fs::remove_dir_all(directory).unwrap();
    if let Some(result) = support::run(
        &SOURCES,
        r#"((java.util.function.Supplier<String>) () -> {
        var reader = new t.ReaderScript.Reader();
        var owner = new t.OwnerScript.Owner();
        if(owner.Run(256)!=65280 || owner.Run(0)!=0) return "authoring";
        var entries = new dev.yog.script.collections.generic.List<t.EntryScript.Entry>();
        for(int i=0;i<256;i++) entries.Add(new t.EntryScript.Entry(i));
        if(reader.Sum(entries)!=65280) return "sum";
        entries.get_Item(127).Set(-100);
        if(reader.At(new t.EntryScript.Entry[]{entries.get_Item(127)},0)!=-100) return "read";
        if(reader.First(entries)!=0 || reader.Sum(entries)!=64826 || reader.SumEach(entries)!=64826) return "identity";
        return reader.Sum(new dev.yog.script.collections.generic.List<t.EntryScript.Entry>())==0 ? "PASS" : "empty";
    }).get()"#,
    ) {
        assert_eq!(result, "PASS");
    }
}

#[test]
fn loan_locals_do_not_grant_ownership_or_mutation() {
    for body in [
        "public void Bad(in List<Entry> entries) { entries[0].Set(1); }",
        "public void Bad(in List<Entry> entries) { let alias = entries[0]; alias.Set(1); }",
        "public void Bad(in List<Entry> entries) { let mut alias = entries[0]; alias = new Entry(0); }",
        "public Entry Bad(in List<Entry> entries) { let alias = entries[0]; return alias; }",
        "public void Bad(in List<Entry> entries) { let alias = entries[0]; let mut items = new List<Entry>(); items.Add(move alias); }",
        "public Entry Bad(in List<Entry> entries) => entries[0];",
        "public void Bad(in List<Entry> entries) { entries.Clear(); }",
        "public void Bad(in Entry[] entries) { entries[0] = new Entry(0); }",
        "public void Bad(in IReadOnlyList<Entry> entries) { entries[0].Set(1); }",
        "public void Bad(in List<Entry> entries) { foreach (let item in entries) { item.Set(1); } }",
        "public void Bad(in List<Entry> entries) { foreach (let item in entries) { let alias = item; } }",
        "public void Bad(in List<Entry> entries) { let item = entries[0]; let alias = item; }",
    ] {
        let text = format!("public sealed class Bad {{ {body} }}");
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
            "{body}"
        );
    }
}
