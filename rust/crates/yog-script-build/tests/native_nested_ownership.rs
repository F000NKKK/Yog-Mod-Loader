//! Direct field construction must preserve owned frame storage.
mod support;
use yog_script_build::native::{NativeSource, lower_project};

const FRAME: &str = r#"
public sealed class Frame {
    private i32[] _words;
    private i32 _budget;
    public Frame(i32[] words, i32 budget) {
        _words = move words;
        _budget = budget;
    }
    public i32 Count => _words.Length;
    public i32 Budget => _budget;
    public readonly i32 At(i32 index) => _words[index];
}
"#;
const CONFIRMED: &str = r#"
public sealed class Confirmed {
    private Frame _frame;
    private i32[] _reply;
    public Confirmed(i32[] words, i32 budget, i32[] reply) {
        _frame = new Frame(move words, budget);
        _reply = move reply;
    }
    public i32 Count => _frame.Count;
    public i32 Budget => _frame.Budget;
    public readonly i32 At(i32 index) => _frame.At(index);
    public readonly i32 ReplyAt(i32 index) => _reply[index];
}
"#;

const JOURNAL: &str = r#"
public sealed class Journal {
    private List<Confirmed> _entries = new List<Confirmed>();
    public i32 Count => _entries.Count;
    public void Record(i32[] words, i32 budget, i32[] reply) {
        let entry = new Confirmed(move words, budget, move reply);
        _entries.Add(move entry);
    }
    public readonly i32 At(i32 entry, i32 index) => _entries[entry].At(index);
    public readonly i32 ReplyAt(i32 entry, i32 index) => _entries[entry].ReplyAt(index);
}
"#;

#[test]
fn nested_constructor_moves_existing_arrays_without_copy() {
    let code = lower_project(&[
        NativeSource {
            name: "Frame.ys",
            text: FRAME,
        },
        NativeSource {
            name: "Confirmed.ys",
            text: CONFIRMED,
        },
        NativeSource {
            name: "Journal.ys",
            text: JOURNAL,
        },
    ])
    .unwrap_or_else(|error| panic!("{error:#?}"))
    .code;
    assert!(
        !code.contains(".clone()") && !code.contains(".to_vec()"),
        "{code}"
    );
    let directory =
        std::env::temp_dir().join(format!("yog-nested-ownership-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            r#"{code}
fn main() {{
    let mut journal = YsJournal::new();
    for budget in 0..1024 {{
        let words = vec![budget, budget ^ 7];
        let reply = vec![-budget, budget + 1];
        let words_address = words.as_ptr();
        let reply_address = reply.as_ptr();
        let confirmed = YsConfirmed::new(words, budget, reply);
        assert_eq!(confirmed.f__frame.f__words.as_ptr(), words_address);
        assert_eq!(confirmed.f__reply.as_ptr(), reply_address);
        assert_eq!(confirmed.ys_Count(), 2);
        assert_eq!(confirmed.ys_Budget(), budget);
        assert_eq!(confirmed.ys_At(1), budget ^ 7);
        assert_eq!(confirmed.ys_ReplyAt(0), -budget);
        let updates = vec![budget, budget ^ 7];
        let reply = vec![-budget, budget + 1];
        let updates_address = updates.as_ptr();
        let reply_address = reply.as_ptr();
        journal.ys_Record(updates, budget, reply);
        let entry = &journal.f__entries[budget as usize];
        assert_eq!(entry.f__frame.f__words.as_ptr(), updates_address);
        assert_eq!(entry.f__reply.as_ptr(), reply_address);
        assert_eq!(journal.ys_At(budget,1), budget ^ 7);
        assert_eq!(journal.ys_ReplyAt(budget,0), -budget);
    }}
    assert_eq!(journal.ys_Count(), 1024);
    let empty = YsConfirmed::new(vec![], i32::MIN, vec![]);
    assert_eq!(empty.ys_Count(), 0);
    assert_eq!(empty.ys_Budget(), i32::MIN);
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
fn nested_constructor_real_jvm_preserves_storage_identity() {
    let Some(result) = support::run(
        &[
            ("Frame.ys", FRAME),
            ("Confirmed.ys", CONFIRMED),
            ("Journal.ys", JOURNAL),
        ],
        r#"
        ((java.util.function.Supplier<String>) () -> {
            try {
                var frameField = t.ConfirmedScript.Confirmed.class.getDeclaredField("_frame");
                var replyField = t.ConfirmedScript.Confirmed.class.getDeclaredField("_reply");
                var wordsField = t.FrameScript.Frame.class.getDeclaredField("_words");
                frameField.setAccessible(true); replyField.setAccessible(true); wordsField.setAccessible(true);
                var journal = new t.JournalScript.Journal();
                for (int budget=0; budget<1024; budget++) {
                    int[] words={budget,budget^7};
                    int[] reply={-budget,budget+1};
                    var confirmed=new t.ConfirmedScript.Confirmed(words,budget,reply);
                    if(wordsField.get(frameField.get(confirmed))!=words || replyField.get(confirmed)!=reply)
                        return "copy";
                    if(confirmed.Count()!=2 || confirmed.Budget()!=budget ||
                       confirmed.At(1)!=(budget^7) || confirmed.ReplyAt(0)!=-budget)
                        return "state";
                    journal.Record(new int[]{budget,budget^7},budget,new int[]{-budget,budget+1});
                    if(journal.At(budget,1)!=(budget^7) || journal.ReplyAt(budget,0)!=-budget)
                        return "list";
                }
                if(journal.Count()!=1024) return "count";
                var empty=new t.ConfirmedScript.Confirmed(new int[0],Integer.MIN_VALUE,new int[0]);
                return empty.Count()==0 && empty.Budget()==Integer.MIN_VALUE ? "PASS" : "empty";
            } catch(ReflectiveOperationException error) { throw new AssertionError(error); }
        }).get()
    "#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn nested_construction_rejects_borrow_alias_use_after_move_and_effectful_arguments() {
    for source in [
        "public sealed class Bad { private Frame _frame; public Bad(in i32[] words) { _frame = new Frame(move words, 1); } }",
        "public sealed class Bad { private Frame _frame; public Bad(ref i32[] words) { _frame = new Frame(move words, 1); } }",
        "public sealed class Bad { private Frame _frame; public Bad(i32[] words) { _frame = new Frame(words, 1); } }",
        "public sealed class Bad { private Frame _frame; private i32[] _reply; public Bad(i32[] words) { _frame = new Frame(move words, 1); _reply = move words; } }",
        "public sealed class Bad { private Frame _frame; public Bad(i64[] words) { _frame = new Frame(move words, 1); } }",
        "public sealed class Bad { private Frame _frame; public Bad(i32[] words) { _frame = new Frame(move words, Budget()); } private i32 Budget() => 3; }",
        "public sealed class Bad { private i32[] _words = new i32[2]; private Frame _frame; public Bad() { _frame = new Frame(move _words, 1); } }",
    ] {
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
