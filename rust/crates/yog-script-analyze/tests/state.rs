//! Declared state (`saved`, `synced`; docs/design/storage.md S3): Yog
//! Data, on an owner.

use yog_ids::script_problem;
use yog_script_analyze::check;

fn codes(src: &str) -> Vec<String> {
    check("A.ys", src)
        .problems
        .into_iter()
        .filter_map(|d| d.code.map(|c| c.to_string()))
        .collect()
}

#[test]
fn saved_state_is_yog_data_on_an_owner() {
    let fine = "using System.Collections.Generic;\n\
                public record Spot(i32 X, i32 Y);\n\
                public enum Mode { Idle, Charging(i32 Rate) }\n\
                extend Player {\n\
                    public saved i32 Visits = 0;\n\
                    public saved List<Spot> Spots = new List<Spot>();\n\
                    public saved Mode Mode = Mode.Idle;\n\
                    public saved Player? Friend = null;\n\
                    public saved ItemId Favourite = new ItemId(\"stick\");\n\
                }\n";
    assert!(codes(fine).is_empty(), "{:?}", check("A.ys", fine).problems);
    let not_data =
        "using System;\nextend World {\n    public saved Func<i32> Later = () => 1;\n}\n";
    assert_eq!(codes(not_data), [script_problem::STATE_TYPE]);
    let no_owner = "public class Plain {\n    public saved i32 Count = 0;\n}\n";
    assert_eq!(codes(no_owner), [script_problem::STATE_OWNER]);
}

/// A `synced` member is the server's: client code reads it, never writes it.
#[test]
fn synced_state_is_written_by_the_server() {
    let types = "extend Player {\n    public synced i32 Charge = 0;\n}\n";
    let fine = format!(
        "{types}server void Fill(Player p) {{ p.Charge += 1; }}\nclient i32 Read(Player p) => p.Charge;\n"
    );
    assert!(
        codes(&fine).is_empty(),
        "{:?}",
        check("A.ys", &fine).problems
    );
    let written = format!("{types}client void Bump(Player p) {{ p.Charge += 1; }}\n");
    assert_eq!(codes(&written), [script_problem::WRONG_SIDE]);
}

/// A `was` (S5): an old save's name of a `saved` member, of its type or
/// a number for a number; only a save has old names.
#[test]
fn was_names_what_an_old_save_called_a_member() {
    let fine = "extend Player {\n    public saved i64 Visits = 0 was Count;\n    public saved i64 Spent = 0 was Paid: i32;\n    public saved f64 Speed = 0 was Rate: i32;\n}\n";
    assert!(codes(fine).is_empty(), "{:?}", check("A.ys", fine).problems);
    let not_saved = "extend Player {\n    public i32 Visits = 0 was Count;\n}\n";
    assert_eq!(codes(not_saved), [script_problem::STATE_WAS]);
    let not_read = "extend Player {\n    public saved i32 Visits = 0 was Count: string;\n}\n";
    assert_eq!(codes(not_read), [script_problem::STATE_WAS]);
}

/// A `saved async` method (storage.md S9): waits only for delays, on an owner.
#[test]
fn saved_methods_wait_only_for_delays() {
    let fine = "using System.Threading.Tasks;\n\
                extend Player {\n\
                    public i32 Done = 0;\n\
                    public saved async Task Cook(i32 n) {\n\
                        await GameTime.Delay(20);\n\
                        await Task.Delay(1.5);\n\
                        await GameTime.NextTick();\n\
                        Done += n;\n\
                    }\n\
                }\n";
    assert!(codes(fine).is_empty(), "{:?}", check("A.ys", fine).problems);
    let other = "using System.Threading.Tasks;\n\
                 extend Player {\n\
                     public saved async Task Wait(Task t) { await t; }\n\
                 }\n";
    assert_eq!(codes(other), [script_problem::SAVED_TASK]);
    let cancellable = "using System.Threading; using System.Threading.Tasks; extend Player { public saved async Task Go(CancellationToken token) { await Task.Delay(1s, token); } }";
    assert_eq!(codes(cancellable), [script_problem::SAVED_TASK]);
    let not_async = "extend Player {\n    public saved void Now() {}\n}\n";
    assert_eq!(codes(not_async), [script_problem::SAVED_TASK]);
    let no_owner = "using System.Threading.Tasks;\npublic class Plain {\n    public saved async Task Go() { await GameTime.NextTick(); }\n}\n";
    assert_eq!(codes(no_owner), [script_problem::STATE_OWNER]);
}
