//! Ownership exchange detaches an existing list before a fallible callback.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const FRAME: &str = r#"
public sealed class Frame {
    private i32 _word;
    public Frame(i32 word) { _word = word; }
    public i32 Word => _word;
}
"#;

const JOURNAL: &str = r#"

public sealed class Journal {
    private List<Frame> _entries = new List<Frame>();
    private i32 _confirmed = 0;
    public i32 Count => _entries.Count;
    public i32 Confirmed => _confirmed;
    public void Record(i32 word) {
        let entry = new Frame(word);
        _entries.Add(move entry);
        _confirmed += 1;
    }
    public i32 Discard() {
        let entries = Memory.Replace(ref _entries, new List<Frame>());
        return entries.Count;
    }
    public i32 ReplayReuse(Action<i32> apply) {
        let mut entries = Memory.Replace(ref _entries, new List<Frame>());
        let count = entries.Count;
        for (let mut i = 0; i < entries.Count; i += 1) {
            apply(entries[i].Word);
        }
        entries.Clear();
        if (_entries.Count == 0) {
            Memory.Replace(ref _entries, move entries);
        }
        _confirmed = 0;
        return count;
    }
    public i32 Replay(Action<i32> apply) {
        let entries = Memory.Replace(ref this._entries, new List<Frame>());
        for (let mut i = 0; i < entries.Count; i += 1) {
            apply(entries[i].Word);
        }
        _confirmed = 0;
        return entries.Count;
    }
}
"#;

#[test]
fn exchange_detaches_native_owned_list_before_callbacks() {
    let code = lower_project(&[
        NativeSource {
            name: "Frame.ys",
            text: FRAME,
        },
        NativeSource {
            name: "Journal.ys",
            text: JOURNAL,
        },
    ])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(
        code.contains("std::mem::replace(&mut self.f__entries, Vec::<YsFrame>::new())"),
        "{code}"
    );
    assert!(
        !code.contains(".clone()") && !code.contains(".to_vec()"),
        "{code}"
    );
    let directory =
        std::env::temp_dir().join(format!("yog-ownership-exchange-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut journal = YsJournal::new();
    for word in 0..1024 {{ journal.ys_Record(word); }}
    let mut seen = Vec::new();
    assert_eq!(journal.ys_Replay(|word| seen.push(word)), 1024);
    assert_eq!(seen, (0..1024).collect::<Vec<_>>());
    assert_eq!(journal.ys_Count(), 0);
    assert_eq!(journal.ys_Confirmed(), 0);
    for word in 0..24 {{ journal.ys_Record(word); }}
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {{
        journal.ys_Replay(|word| {{ if word == 7 {{ panic!("fault"); }} }});
    }}));
    assert!(result.is_err());
    assert_eq!(journal.ys_Count(), 0);
    assert_eq!(journal.ys_Confirmed(), 24);
    assert_eq!(journal.ys_Replay(|_| panic!("empty should not replay")), 0);
    assert_eq!(journal.ys_Confirmed(), 0);
    journal.ys_Record(88);
    assert_eq!(journal.ys_Discard(), 1);
    assert_eq!(journal.ys_Count(), 0);
    journal.ys_Record(99);
    assert_eq!(journal.ys_Replay(|word| assert_eq!(word, 99)), 1);
    // Capacity and identity survive successful replay across repeated refills.
    for word in 0..1024 {{ journal.ys_Record(word); }}
    let pointer = journal.f__entries.as_ptr();
    let capacity = journal.f__entries.capacity();
    for _ in 0..16 {{
        assert_eq!(journal.ys_ReplayReuse(|_| {{}}), 1024);
        assert_eq!(journal.f__entries.as_ptr(), pointer);
        assert_eq!(journal.f__entries.capacity(), capacity);
        assert_eq!(journal.ys_Count(), 0);
        for word in 0..1024 {{ journal.ys_Record(word); }}
        assert_eq!(journal.f__entries.as_ptr(), pointer);
    }}
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {{
        journal.ys_ReplayReuse(|word| {{ if word == 7 {{ panic!("fault"); }} }});
    }}));
    assert!(result.is_err());
    assert_eq!(journal.ys_Count(), 0);
    assert_eq!(journal.f__entries.capacity(), 0);
    assert_eq!(journal.ys_Confirmed(), 1024);
}}
"#
        ),
    )
    .unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let binary = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let result = std::process::Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            std::process::Command::new(binary)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn exchange_detaches_real_jvm_list_before_callbacks() {
    let Some(result) = support::run(
        &[("Frame.ys", FRAME), ("Journal.ys", JOURNAL)],
        r#"
    ((java.util.function.Supplier<String>) () -> {
        try {
            var journal = new t.JournalScript.Journal();
            var field = journal.getClass().getDeclaredField("_entries");
            field.setAccessible(true);
            var prior = field.get(journal);
            for (int i=0;i<1024;i++) journal.Record(i);
            var seen = new java.util.ArrayList<Integer>();
            if(journal.Replay(word -> {
                if(journal.Count()!=0) throw new AssertionError("not detached");
                seen.add(word);
            })!=1024 || seen.size()!=1024 || journal.Confirmed()!=0) return "state";
            if(field.get(journal)==prior) return "same list";
            for(int i=0;i<1024;i++) if(seen.get(i)!=i) return "order";
            for(int i=0;i<24;i++) journal.Record(i);
            try {
                journal.Replay(word -> {if(word==7) throw new IllegalStateException("fault");});
                return "missing fault";
            } catch(IllegalStateException expected) {}
            if(journal.Count()!=0 || journal.Confirmed()!=24) return "fault state";
            if(journal.Replay(word -> {throw new AssertionError("empty");})!=0 || journal.Confirmed()!=0) return "empty";
            journal.Record(88);
            if(journal.Discard()!=1 || journal.Count()!=0) return "discard";
            journal.Record(99);
            if(journal.Replay(word -> {if(word!=99)throw new AssertionError("word");})!=1) return "reuse";
            for(int i=0;i<1024;i++) journal.Record(i);
            var retained = field.get(journal);
            for(int cycle=0;cycle<16;cycle++) {
                if(journal.ReplayReuse(word -> {
                    if(journal.Count()!=0) throw new AssertionError("not detached");
                })!=1024 || field.get(journal)!=retained || journal.Count()!=0) return "retain";
                for(int i=0;i<1024;i++) journal.Record(i);
                if(field.get(journal)!=retained) return "refill";
            }
            try {
                journal.ReplayReuse(word -> {if(word==7) throw new IllegalStateException("fault");});
                return "missing fault";
            } catch(IllegalStateException expected) {}
            if(field.get(journal)==retained || journal.Count()!=0 || journal.Confirmed()!=1024) return "fault reuse";
            journal.Record(55);
            journal.ReplayReuse(word -> journal.Record(56));
            return journal.Count()==1 && journal.Discard()==1 ? "PASS" : "reentrant loss";
        } catch(ReflectiveOperationException error) {throw new AssertionError(error);}
    }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn exchange_rejects_non_owned_or_non_fresh_places_in_both_backends() {
    for source in [
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run(in List<Frame> other) { Memory.Replace(ref _items,move other); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run(List<Frame> other) { Memory.Replace(ref _items,move other); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run() { let alias=_items; Memory.Replace(ref _items,move alias); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run(bool test) { let mut old=Memory.Replace(ref _items,new List<Frame>()); if(test) { old=_items; } Memory.Replace(ref _items,move old); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run() { let old=Memory.Replace(ref _items,new List<Frame>()); Memory.Replace(ref _items,move old); Memory.Replace(ref _items,move old); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run() { let mut old=Memory.Replace(ref _items,new List<Frame>()); let f = () => old.Count; Memory.Replace(ref _items,move old); } }",
        "public sealed class Bad { private readonly List<Frame> _items = new List<Frame>(); public void Run() { let old=Memory.Replace(ref _items,new List<Frame>()); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public readonly void Run() { let old=Memory.Replace(ref _items,new List<Frame>()); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run() { let old=Memory.Replace(ref _items,_items); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run(in List<Frame> other) { let old=Memory.Replace(ref _items,other); } }",
        "public sealed class Bad { public List<Frame> Items = new List<Frame>(); public void Run() { let old=Memory.Replace(ref Items,new List<Frame>()); } }",
        "public sealed class Bad { private List<Frame> _items = new List<Frame>(); public void Run() { let mut _items=new List<Frame>(); let old=Memory.Replace(ref _items,new List<Frame>()); } }",
    ] {
        let others =
            yog_script_analyze::declarations("Frame.ys", FRAME, yog_script_analyze::Env::default());
        let checked = yog_script_analyze::check_in(
            "Bad.ys",
            source,
            yog_script_analyze::Env {
                others: &[&others],
                ..Default::default()
            },
        );
        assert!(checked.problems.iter().any(|p| p.is_error()), "{source}");
        assert!(
            lower_project(&[
                NativeSource {
                    name: "Frame.ys",
                    text: FRAME
                },
                NativeSource {
                    name: "Bad.ys",
                    text: source
                }
            ])
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn an_authored_memory_class_is_not_the_library_exchange() {
    let source = r#"
public sealed class Memory {
    public static i32 Replace(i32 value) => value + 1;
}
public sealed class Caller {
    public static i32 Run(i32 value) => Memory.Replace(value);
}
"#;
    let checked = yog_script_analyze::check("Caller.ys", source);
    assert!(
        !checked.problems.iter().any(|p| p.is_error()),
        "{:#?}",
        checked.problems
    );
    let Some(result) = support::run(&[("Caller.ys", source)], "t.CallerScript.Caller.Run(7)")
    else {
        return;
    };
    assert_eq!(result, "8");
}

#[test]
fn reflected_exchange_returns_previous_and_writes_back_replacement() {
    let Some(result) = support::run(
        &[],
        r#"
    ((java.util.function.Supplier<String>) () -> {
        var original = new dev.yog.script.collections.generic.List<Integer>();
        var fresh = new dev.yog.script.collections.generic.List<Integer>();
        original.Add(73);
        var method = dev.yog.script.Type.Of(dev.yog.script.Memory.class).GetMethod("Replace")
            .MakeGenericMethod(new dev.yog.script.Type[]{dev.yog.script.Type.Of(Integer.class)});
        Object[] args = {original, fresh};
        var prior = method.Invoke(null, args);
        return prior==original && args[0]==fresh && original.Count()==1 && fresh.Count()==0
            ? "PASS" : "incorrect ref writeback";
    }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn moved_exchange_checks_binding_provenance_on_every_path() {
    let source = |body: &str| {
        format!(
            r#"
public sealed class Journal {{
    private List<i32> _items = new List<i32>();
    private void Rebind(ref List<i32> list) {{ list = _items; }}
    public void Run(bool condition) {{ {body} }}
}}
"#
        )
    };
    let valid = [
        "let mut owned=new List<i32>(); owned.Add(5); Memory.Replace(ref _items,move owned);",
        "let old=Memory.Replace(ref _items,new List<i32>()); let nested=new List<List<i32>> { Memory.Replace(ref _items,move old) };",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); old.Clear(); Memory.Replace(ref _items,move old);",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); if(condition) { old.Clear(); } Memory.Replace(ref _items,move old);",
        "let old=Memory.Replace(ref _items,new List<i32>()); i32 Unrelated() => 5; Memory.Replace(ref _items,move old);",
        "let old=Memory.Replace(ref _items,new List<i32>()); { let old=new List<i32>(); Func<i32> read=()=>old.Count; } Memory.Replace(ref _items,move old);",
    ];
    for body in valid {
        let checked = yog_script_analyze::check("Journal.ys", &source(body));
        assert!(
            !checked.problems.iter().any(|p| p.is_error()),
            "{body}: {:#?}",
            checked.problems
        );
    }
    let invalid = [
        "let old=_items; Memory.Replace(ref _items,move old);",
        "let old=_items; let nested=new List<List<i32>> { Memory.Replace(ref _items,move old) };",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); Rebind(ref old); Memory.Replace(ref _items,move old);",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); if(condition) { old=_items; } Memory.Replace(ref _items,move old);",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); Func<i32> read=()=>old.Count; Memory.Replace(ref _items,move old);",
        "let mut old=Memory.Replace(ref _items,new List<i32>()); Memory.Replace(ref _items,move old); i32 Read() => old.Count;",
    ];
    for body in invalid {
        let checked = yog_script_analyze::check("Journal.ys", &source(body));
        assert!(
            checked.problems.iter().any(|p| p.is_error()
                && p.code
                    .as_ref()
                    .is_some_and(|code| code.to_string() == yog_ids::script_problem::BORROW)),
            "{body}: {:#?}",
            checked.problems
        );
    }
}
