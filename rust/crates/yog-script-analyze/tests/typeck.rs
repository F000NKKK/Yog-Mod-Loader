//! Types checked (`yog_script_analyze::check_with`): what doesn't fit.

use yog_ids::script_problem;
use yog_script_analyze::index::{Class, ClassIndex, Member, Side, access};
use yog_script_analyze::{check, check_with};

fn codes(src: &str) -> Vec<String> {
    codes_of(check("A.ys", src).problems)
}

fn codes_of(problems: Vec<yog_data::Diagnostic>) -> Vec<String> {
    problems
        .into_iter()
        .filter_map(|d| d.code.map(|c| c.to_string()))
        .collect()
}

#[test]
fn values_fit_their_types() {
    assert_eq!(
        codes("void F() {\n    i32 a = \"x\";\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(codes("i32 F() => true;\n"), [script_problem::TYPE_MISMATCH]);
    assert_eq!(
        codes("void F(bool b) {\n    if (1 + 2) b = false;\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    // Widening, literals of any number, units.
    let fine = "f64 F(i32 a) {\n    i64 b = a;\n    f32 c = 2.0;\n    Ticks t = 5;\n    Seconds s = 250ms;\n    return a;\n}\n";
    assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    // Real time and the game's ticks never mix (its tick rate changes).
    for mixed in ["Seconds s = 5t;", "Ticks t = 5s;"] {
        assert_eq!(
            codes(&format!("void F() {{\n    {mixed}\n}}\n")),
            [script_problem::TYPE_MISMATCH]
        );
    }
}

#[test]
fn null_needs_a_nullable() {
    assert_eq!(
        codes("record Pos(i32 X);\nvoid F() {\n    Pos p = null;\n}\n"),
        [script_problem::NULLABLE]
    );
    assert!(codes("record Pos(i32 X);\nvoid F() {\n    Pos? p = null;\n}\n").is_empty());
    let src = "record Pos(i32 X);\ni32 F(Pos? p) => p.X;\n";
    assert_eq!(codes(src), [script_problem::NULLABLE]);
    assert!(codes("record Pos(i32 X);\ni32 F(Pos? p) => p?.X ?? 0;\n").is_empty());
}

#[test]
fn members_and_calls_are_the_types() {
    let src = "record Pos(i32 X) {\n    i32 Twice() => X * 2;\n}\ni32 F(Pos p) => p.Y;\n";
    assert_eq!(codes(src), [script_problem::UNKNOWN_MEMBER]);
    let src = "i32 Area(i32 w, i32 h) => w * h;\ni32 F() => Area(1);\n";
    assert_eq!(codes(src), [script_problem::WRONG_ARGS]);
    let src = "i32 Area(i32 w, i32 h) => w * h;\ni32 F() => Area(1, \"2\");\n";
    assert_eq!(codes(src), [script_problem::TYPE_MISMATCH]);
    // A component's members on its owner.
    let src = "component Charge(i32 capacity) {\n    public i32 Energy = 0;\n}\n\
               block Charger has Charge(10) { }\ni32 F(Charger c) => c.Energy + c.Charge.Energy;\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
}

/// `with` copies a record or a struct, its members named and fitting.
#[test]
fn with_copies_records_and_structs() {
    let types = "record Pos(i32 X, i32 Y);\nstruct Pt {\n    public i32 X;\n}\nclass Box {\n    public i32 X;\n}\n";
    let ok =
        format!("{types}Pos F(Pos p) => p with {{ Y = 1 }};\nPt G(Pt p) => p with {{ X = 2 }};\n");
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    let class = format!("{types}Box F(Box b) => b with {{ X = 1 }};\n");
    assert_eq!(codes(&class), [script_problem::TYPE_MISMATCH]);
    let unknown = format!("{types}Pos F(Pos p) => p with {{ Z = 1 }};\n");
    assert_eq!(codes(&unknown), [script_problem::UNKNOWN_MEMBER]);
    let wrong = format!("{types}Pos F(Pos p) => p with {{ X = \"1\" }};\n");
    assert_eq!(codes(&wrong), [script_problem::TYPE_MISMATCH]);
}

/// `out let x` is of the type its parameter gives.
#[test]
fn out_let_takes_its_parameters_type() {
    let src = "bool Half(i32 n, out i32 half) {\n    half = n / 2;\n    return true;\n}\n\
               string F() {\n    Half(4, out let h);\n    string s = h;\n    return s;\n}\n";
    assert_eq!(codes(src), [script_problem::TYPE_MISMATCH]);
}

/// A method where a delegate goes: the overload of its shape, its result
/// typing a generic call.
#[test]
fn method_groups_are_delegates() {
    let base = "using System.Linq;\nclass Calc {\n    public i32 Times(i32 x) => x;\n    public static i32 Plus(i32 x) => x;\n}\n\
                i32 Twice(i32 x) => x * 2;\n";
    let ok = format!(
        "{base}void F(Calc c, List<i32> xs) {{\n    Func<i32, i32> f = Twice;\n    Func<i32, i32> g = c.Times;\n    Func<i32, i32> h = Calc.Plus;\n    List<i32> ys = xs.Select(Twice).ToList();\n}}\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    let shape = format!("{base}void F() {{\n    Func<string, i32> f = Twice;\n}}\n");
    assert_eq!(codes(&shape), [script_problem::TYPE_MISMATCH]);
    let inferred = format!(
        "{base}void F(List<i32> xs) {{\n    List<string> ys = xs.Select(Twice).ToList();\n}}\n"
    );
    assert_eq!(codes(&inferred), [script_problem::TYPE_MISMATCH]);
}

/// `async` and `await`: a `Task<T>`'s method returns a `T`, `await` of it
/// is one; what isn't a task can't be awaited.
#[test]
fn async_methods_give_tasks() {
    let base = "using System.Threading.Tasks;\n\
                async Task<i32> Two() {\n    await Task.Delay(1s);\n    return 2;\n}\n";
    let ok =
        format!("{base}async Task F() {{\n    i32 x = await Two();\n    await Task.Yield();\n}}\n");
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    // An `async` lambda's `return` gives its task's value.
    let lambda = format!(
        "{base}void F() {{\n    Func<i32, Task<i32>> f = async x => {{\n        await Task.Yield();\n        return x * 2;\n    }};\n}}\n"
    );
    assert!(codes(&lambda).is_empty(), "{:?}", codes(&lambda));
    for wrong in [
        "async Task F() {\n    string s = await Two();\n}\n",
        "async Task<i32> F() {\n    return \"x\";\n}\n",
        "async i32 F() {\n    return 1;\n}\n",
        "async Task F() {\n    await 3;\n}\n",
    ] {
        assert_eq!(
            codes(&format!("{base}{wrong}")),
            [script_problem::TYPE_MISMATCH],
            "{wrong}"
        );
    }
}

/// A content declaration is its file's behaviour: what the block is is
/// said in its `.yblock`, so a property here is an error.
#[test]
fn content_props_are_its_files() {
    assert_eq!(
        codes("block Lamp {\n    Hardness = 2.0;\n}\n"),
        [script_problem::CONTENT_PROPERTY]
    );
    assert_eq!(
        codes("item Gem {\n    MaxStack = 16;\n    FireResistant = true;\n}\n"),
        [
            script_problem::CONTENT_PROPERTY,
            script_problem::CONTENT_PROPERTY
        ]
    );
}

/// With the mod's content files known, a declaration without its file
/// (`lamp.yblock`) is an error; one with it, of the same kind, binds.
#[test]
fn content_binds_to_its_file() {
    let content = [
        ("block".to_string(), "test:lamp".to_string()),
        ("item".to_string(), "test:gem".to_string()),
    ];
    let check = |src: &str| {
        let env = yog_script_analyze::Env {
            content: Some(&content),
            ..Default::default()
        };
        codes_of(yog_script_analyze::check_in("A.ys", src, env).problems)
    };
    assert!(check("block Lamp {\n    public i32 Uses = 0;\n}\nitem Gem { }\n").is_empty());
    assert_eq!(check("block Glow { }\n"), [script_problem::NO_CONTENT_FILE]);
    assert_eq!(
        check("item Lamp { }\n"),
        [script_problem::NO_CONTENT_FILE],
        "a block's file isn't an item's"
    );
}

/// Content is its kind's object (`BlockObject`): its events, its place.
#[test]
fn content_inherits_its_kinds_object() {
    let src = "block Lamp {\n    public i32 Uses = 0;\n    Lamp() {\n        Use += player => {\n            Uses += 1;\n        };\n    }\n    i32 Height() => Pos.Y;\n}\n\
               item Gem {\n    Gem() {\n        Use += player => { };\n    }\n}\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
}

/// A command's methods take who ran it first, then what the game parses;
/// what one requires is a `bool`.
#[test]
fn commands_take_a_sender_and_parsed_arguments() {
    let ok = "command \"charge\" {\n    server string Fill(Sender source, Player target, i32 amount = 1) requires !source.IsConsole => \"ok\";\n}\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    assert_eq!(
        codes("command \"charge\" {\n    void Fill(i32 amount) { }\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes("command \"charge\" {\n    void Fill(Sender source, bool[] all) { }\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes("command \"charge\" {\n    void Fill(Sender source) requires 1 { }\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
}

/// The game's classes by C#'s names, and their sides.
fn game() -> ClassIndex {
    let m = |name: &str, desc: &str| Member {
        name: name.into(),
        desc: desc.into(),
        access: access::PUBLIC,
    };
    let class = |name: &str, side, methods| Class {
        name: name.into(),
        side,
        access: access::PUBLIC,
        extends: None,
        implements: vec![],
        fields: vec![],
        methods,
    };
    ClassIndex {
        mc: "1.21.1".into(),
        classes: vec![
            class(
                "net/minecraft/world/entity/player/Player",
                Side::Shared,
                vec![m("getHealth", "()F"), m("isAlive", "()Z")],
            ),
            class("net/minecraft/client/Minecraft", Side::Client, vec![]),
        ],
    }
}

#[test]
fn the_games_classes_are_a_yns_files_only() {
    let index = game();
    let yns = |src: &str| {
        let src = format!(
            "targets mc 1.21.1..1.21.1;\nusing Player = System.Game.World.Entity.Player.Player;\nusing System.Game.Client;\n{src}"
        );
        codes_of(check_with("a.yns", &src, Some(&index)).problems)
    };
    assert!(yns("f32 F(Player p) => p.Health;\nbool G(Player p) => p.IsAlive;\n").is_empty());
    assert_eq!(
        yns("i32 F(Player p) => p.Mana;\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
    assert_eq!(
        yns("i32 F(Player p) => p.Health;\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        yns("server void F(Minecraft mc) { }\n"),
        [script_problem::WRONG_SIDE]
    );
    assert!(yns("client void F(Minecraft mc) { }\n").is_empty());
    // What `extend` adds sits beside the game's members.
    assert!(
        yns("extend Player {\n    public i32 Visits = 0;\n}\ni32 F(Player p) => p.Visits;\n")
            .is_empty()
    );
    // As in C#, a name two `using`s bring in (`Yog`, every file's, among
    // them) is ambiguous: an alias, as above, or the full name settles it.
    let ambiguous = "targets mc 1.21.1..1.21.1;\nusing System.Game.World.Entity.Player;\nf32 F(Player p) => 1;\n";
    let found = codes_of(check_with("a.yns", ambiguous, Some(&index)).problems);
    assert_eq!(found, [script_problem::AMBIGUOUS]);
    assert!(yns("f32 F(System.Game.World.Entity.Player.Player p) => p.Health;\n").is_empty());
    assert_eq!(
        yns("i32 F(Yog.Player p) => p.Health;\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
    // A `.ys` reaches Yog, not the game: `Player` is Yog's there.
    let ys = codes_of(check_with("A.ys", "i32 F(Player p) => p.Mana;\n", Some(&index)).problems);
    assert_eq!(ys, [script_problem::UNKNOWN_MEMBER]);
    // A `.ys` naming `System.Game` is told the game's classes are a `.yns`'s.
    let ys = codes_of(
        check_with(
            "A.ys",
            "void F(System.Game.Client.Minecraft mc) { }\n",
            Some(&index),
        )
        .problems,
    );
    assert_eq!(ys, [script_problem::TARGETS]);
}

/// A `.ys` reaches Yog: its handles' methods (each action whose first
/// field is the handle's subject), its domains' groups, what they answer.
#[test]
fn yogs_surface_is_typed() {
    let fine = "server void F(Player p, World w) {\n    bool given = p.GiveItem(\"minecraft:diamond\", 1);\n    \
                let info = p.Info();\n    i32 level = info?.XpLevel ?? 0;\n    bool flies = info!.MayFly;\n    \
                w.SetTime(6000);\n    Chat.Broadcast(\"hello\");\n    let online = Player.Online();\n}\n";
    assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    assert_eq!(
        codes("void F(Player p) {\n    p.GiveItem(1);\n}\n"),
        [script_problem::WRONG_ARGS]
    );
    assert_eq!(
        codes("void F(Player p) {\n    p.Fly();\n}\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
    assert_eq!(
        codes("void F(Player p) {\n    i32 k = p.Kick(\"bye\");\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes("i32 F(Player p) => p.Info()!.Mana;\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
    assert_eq!(
        codes("void F() {\n    Chat.Shout(\"hi\");\n}\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
}

/// `namespace` and `using` as in C#.
#[test]
fn namespaces_and_usings_work_as_in_csharp() {
    let src = "namespace Charge.Machines;\n\nrecord Pos(i32 X);\ni32 F(Pos p) => p.X;\ni32 G(Charge.Machines.Pos p) => p.Y;\n";
    assert_eq!(codes(src), [script_problem::UNKNOWN_MEMBER]);
    let src = "namespace Charge {\n    record Pos(i32 X);\n}\nnamespace Other {\n    using Charge;\n    i32 F(Pos p) => p.Y;\n}\n";
    assert_eq!(codes(src), [script_problem::UNKNOWN_MEMBER]);
    // An alias of a namespace; the static members of a type.
    let src = "using Y = Yog;\nusing static Yog.Chat;\nvoid F(Y.Player p) {\n    bool sent = Broadcast(\"hi\");\n    Broadcast(1, 2);\n}\n";
    assert_eq!(codes(src), [script_problem::WRONG_ARGS]);
}

/// Events as C#'s: declared, subscribed (`+=` a lambda typed by the event,
/// or a method of its signature), raised; Yog's are its groups'.
#[test]
fn events_work_as_in_csharp() {
    let fine = "mod M {\n    M() {\n        Player.Join += e => Chat.Broadcast(e.PlayerName);\n        \
                Block.Break += OnBreak;\n    }\n    void OnBreak(Block.BreakArgs e) { }\n}\n";
    assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    // The lambda's parameter is the event's arguments: their members only.
    assert_eq!(
        codes("mod M {\n    M() {\n        Player.Join += e => e.Mana;\n    }\n}\n"),
        [script_problem::UNKNOWN_MEMBER]
    );
    // A method of another signature isn't one.
    let src = "mod M {\n    M() {\n        Player.Join += OnBreak;\n    }\n    void OnBreak(Block.BreakArgs e) { }\n}\n";
    assert_eq!(codes(src), [script_problem::TYPE_MISMATCH]);
    // An event of one's own: declared, subscribed, raised.
    let own = "class Battery {\n    public event Action<i32> Charged;\n    void Fill() {\n        Charged += n => { i32 twice = n * 2; };\n        \
               Charged?.Invoke(3);\n        Charged(\"three\");\n    }\n}\n";
    assert_eq!(codes(own), [script_problem::TYPE_MISMATCH]);
}

#[test]
fn classes_inherit_as_in_csharp() {
    let types = "interface ITick { void Tick(); }\nclass Machine : ITick { public i32 Rate = 1; public void Tick() {} }\n\
                 class Battery : Machine { public i32 Boost() => base.Rate + Rate; }\nclass Other {}\n";
    // Members come from the base class; a derived object goes where its base is wanted.
    let ok = format!(
        "{types}void F() {{ let mut b = new Battery(); i32 r = b.Rate; b.Tick(); Machine m = move b; ITick t = new Battery(); }}\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    // Not the other way, nor an unrelated type.
    let bad =
        format!("{types}void F() {{ Battery b = new Machine(); Machine m = new Other(); }}\n");
    assert_eq!(
        codes(&bad),
        [script_problem::TYPE_MISMATCH, script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn inheritance_follows_csharps_rules() {
    let base = "interface ITick { void Tick(); }\nabstract class Machine { public abstract i32 Rate(); \
                public virtual void Glow() {} }\nsealed class Final {}\n";
    let ok = format!(
        "{base}class Battery : Machine, ITick {{ public override i32 Rate() => 4; public override void Glow() {{}} \
         public void Tick() {{}} }}\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    let cases = [
        // An abstract member left, an interface member left.
        "class A : Machine, ITick {}",
        // The base class after an interface.
        "class A : ITick, Machine { public override i32 Rate() => 1; public void Tick() {} }",
        // A sealed class inherited.
        "class A : Final {}",
        // An override of nothing.
        "class A { public override void Glow() {} }",
        // A struct inheriting a class.
        "struct A : Final {}",
    ];
    let counts = [2, 1, 1, 1, 1];
    for (case, count) in cases.iter().zip(counts) {
        let found = codes(&format!("{base}{case}\n"));
        assert_eq!(found, vec![script_problem::INHERIT; count], "{case}");
    }
    // An abstract class isn't made.
    assert_eq!(
        codes(&format!("{base}void F() {{ let m = new Machine(); }}\n")),
        [script_problem::INHERIT]
    );
}

#[test]
fn enums_are_rusts() {
    let mode = "enum Mode { Idle, Charging(i32 Rate), Full }\n";
    let ok = format!(
        "{mode}string F(Mode m) => m switch {{ Mode.Idle => \"idle\", Mode.Charging(let r) when r > 3 => \"fast\", \
         Mode.Charging(let r) => \"slow\", Mode.Full => \"full\" }};\nMode G() => Mode.Charging(4);\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    // A case's data has its type; a case left out is an error.
    assert_eq!(
        codes(&format!("{mode}Mode G() => Mode.Charging(\"x\");\n")),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes(&format!(
            "{mode}string F(Mode m) => m switch {{ Mode.Idle => \"a\", Mode.Charging(let r) when r > 3 => \"b\", Mode.Full => \"c\" }};\n"
        )),
        [script_problem::NOT_EXHAUSTIVE]
    );
    assert!(
        codes(&format!(
            "{mode}string F(Mode m) => m switch {{ Mode.Idle => \"a\", _ => \"b\" }};\n"
        ))
        .is_empty()
    );
    // What a case's pattern binds is typed.
    assert_eq!(
        codes(&format!(
            "{mode}string F(Mode m) => m switch {{ Mode.Charging(let r) => r, _ => \"b\" }};\n"
        )),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn generics_are_csharps() {
    let types = "class Box<T> { public T Value; public void Put(T v) {} public T Get() => Value; }\n\
                 static T Max<T>(T a, T b) => a;\n";
    // A generic's members with its arguments; a method's inferred from the call.
    let ok = format!(
        "{types}void F(Box<i32> b) {{ i32 v = b.Value; i32 g = b.Get(); b.Put(3); i32 m = Max(1, 2); string s = Max(\"a\", \"b\"); }}\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    let bad = format!(
        "{types}void F(Box<i32> b) {{ string v = b.Value; b.Put(\"x\"); string m = Max(1, 2); }}\n"
    );
    assert_eq!(
        codes(&bad),
        [
            script_problem::TYPE_MISMATCH,
            script_problem::TYPE_MISMATCH,
            script_problem::TYPE_MISMATCH
        ]
    );
}

#[test]
fn values_copy_and_objects_move() {
    let types = "record struct Pos(i32 X, i32 Y);\nstruct Bag(List<i32> items) { public List<i32> Items = items; }\n\
                 class Box {}\nstatic void Keep(Box b) {}\n";
    // A `Copy` struct copies; an object, a struct holding a collection, a list move.
    assert!(
        codes(&format!(
            "{types}void F(Pos p) {{ let q = p; Pos r = p; }}\n"
        ))
        .is_empty()
    );
    let bad = format!(
        "{types}void F(Box b, Bag g, List<i32> xs) {{ let c = b; let h = g; let ys = xs; Keep(b); }}\n"
    );
    assert_eq!(codes(&bad), vec![script_problem::PASS; 4]);
    let ok = format!("{types}void F(Box b, Box c) {{ let d = move b; Keep(move c); }}\n");
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
}

#[test]
fn what_is_lent_read_only_isnt_changed() {
    let types = "class Box { public i32 N; public readonly i32 Get() => N; public void Bump() { N += 1; } \
                 public readonly void Peek() { Bump(); } }\nreadonly struct P(i32 x) { public i32 X = x; public void M() { X = 1; } }\n";
    let bad = format!(
        "{types}void F(in Box i) {{ let b = new Box(); b.N = 1; b.Bump(); i.Bump(); i.N = 2; }}\n"
    );
    // A readonly member's `this` (Peek, P.M) and each write through a let or an in.
    assert_eq!(
        codes(&bad),
        vec![script_problem::BORROW; 6],
        "{:?}",
        codes(&bad)
    );
    let ok = format!(
        "{types}void F(in Box i, ref Box r) {{ let mut b = new Box(); b.N = 1; b.Bump(); i32 n = i.Get(); r.Bump(); }}\n"
    );
    assert_eq!(
        codes(&ok),
        vec![script_problem::BORROW; 2],
        "{:?}",
        codes(&ok)
    );
}

#[test]
fn what_implements_a_readonly_member_is_readonly() {
    let types = "interface ICounter { readonly i32 Get(); }\n";
    // Called through an `in ICounter`, it mustn't change its object.
    let bad = format!(
        "{types}class C : ICounter {{ public i32 N; public i32 Get() {{ N += 1; return N; }} }}\n"
    );
    assert_eq!(codes(&bad), [script_problem::BORROW], "{:?}", codes(&bad));
    let ok = format!(
        "{types}class C : ICounter {{ public i32 N; public readonly i32 Get() => N; }}\n\
                      i32 F(in ICounter c) => c.Get();\n"
    );
    assert!(codes(&ok).is_empty(), "{:?}", codes(&ok));
    // Unmarked, it's `readonly` all the same: `object`'s `ToString` overridden.
    let implied = "class Tag { public string Name = \"t\"; public override string ToString() => Name; }\n\
                   string F(in Tag t) => t.ToString();\n";
    assert!(codes(implied).is_empty(), "{:?}", codes(implied));
}

#[test]
fn records_never_change() {
    let types = "record Pos(i32 X, i32 Y);\n";
    // Shared freely (Copy), never written, even through a `let mut`.
    let src = format!("{types}void F(Pos p) {{ let q = p; let mut r = p; r.X = 2; }}\n");
    assert_eq!(codes(&src), [script_problem::BORROW], "{:?}", codes(&src));
    // Not by its own members either.
    let own = "record Pos(i32 X) { public void Move() { X = 1; } }\n";
    assert_eq!(codes(own), [script_problem::ASSIGN_TO_CONSTANT]);
}

#[test]
fn sending_to_the_server_is_declared() {
    let src = "void F(List<u8> bytes) { bool sent = Net.SendToServer(\"m:c\", move bytes); }\n";
    let undeclared = yog_script_analyze::check_in("A.ys", src, yog_script_analyze::Env::default());
    assert_eq!(codes_of(undeclared.problems), [script_problem::UNDECLARED]);
    let env = yog_script_analyze::Env {
        to_server: true,
        ..Default::default()
    };
    let declared = yog_script_analyze::check_in("A.ys", src, env);
    assert!(codes_of(declared.problems).is_empty());
}

#[test]
fn an_indexer_is_called_by_brackets() {
    let grid = "class Grid {\n    public i32 this[i32 i] { get => i * 2; }\n}\n";
    let fine = format!("{grid}i32 F(Grid g) => g[3];\n");
    assert!(codes(&fine).is_empty(), "{:?}", codes(&fine));
    assert_eq!(
        codes(&format!("{grid}i32 F(Grid g) => g[\"a\"];\n")),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes(&format!("{grid}string F(Grid g) => g[1];\n")),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn a_get_only_indexer_isnt_written() {
    let grid = "class Grid {\n    public i32 this[i32 i] { get => i; }\n}\n";
    assert_eq!(
        codes(&format!("{grid}void F(Grid g) {{\n    g[0] = 1;\n}}\n")),
        [script_problem::ASSIGN_TO_CONSTANT]
    );
    let set = "class Grid {\n    public i32 this[i32 i] { get => i; set { } }\n}\n";
    let fine = format!("{set}void F(Grid g) {{\n    g[0] = 1;\n}}\n");
    assert!(codes(&fine).is_empty(), "{:?}", codes(&fine));
}

#[test]
fn a_setter_takes_its_value() {
    let src = "class Grid {\n    List<i32> _cells = [0, 0];\n    public i32 this[i32 i] {\n        get => _cells[i];\n        set { _cells[i] = value; }\n    }\n}\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
}

#[test]
fn inherited_members_take_their_bases_arguments() {
    let types = "interface IBox<T> {\n    T Get();\n}\n\
                 class IntBox : IBox<i32> {\n    public i32 Get() => 1;\n}\n\
                 interface IPair<TFirst, TSecond> : IBox<TSecond> {\n    TFirst First();\n}\n";
    let fine =
        format!("{types}i32 F(IntBox b) => b.Get();\nstring G(IPair<i32, string> p) => p.Get();\n");
    assert!(codes(&fine).is_empty(), "{:?}", codes(&fine));
    assert_eq!(
        codes(&format!(
            "{types}string F(IPair<i32, string> p) => p.First();\n"
        )),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn a_type_is_its_name_and_arity() {
    let types =
        "class Box {\n    public i32 Size = 0;\n}\nclass Box<T> {\n    public T Value;\n}\n";
    let fine = format!("{types}i32 F(Box b) => b.Size;\nstring G(Box<string> b) => b.Value;\n");
    assert!(codes(&fine).is_empty(), "{:?}", codes(&fine));
    assert_eq!(
        codes(&format!("{types}i32 F(Box<string> b) => b.Size;\n")),
        [script_problem::UNKNOWN_MEMBER]
    );
}

#[test]
fn a_delegate_is_a_type_of_methods() {
    let fine = "delegate i32 Scale(i32 x);\n\
                bool Even(i32 n) => n % 2 == 0;\n\
                i32 F() {\n    Scale twice = x => x * 2;\n    Predicate<i32> even = Even;\n    return twice(3) + twice.Invoke(4);\n}\n\
                bool G(Func<i32, string, bool> f) => f(1, \"a\");\n";
    assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    assert_eq!(
        codes("delegate i32 Scale(i32 x);\nstring F(Scale s) => s(1);\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes("delegate i32 Scale(i32 x);\nvoid F() {\n    Scale s = (string x) => 1;\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn an_event_is_of_any_delegate_type() {
    let src = "class Args : EventArgs {\n    public i32 Count = 0;\n}\n\
               class Button {\n    public event EventHandler<Args> Clicked;\n    \
               public void Click() { Clicked?.Invoke(this, new Args()); }\n}\n\
               void F(Button b) {\n    b.Clicked += (sender, e) => { i32 n = e.Count; };\n}\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
}

const ENERGY: &str = "public struct Energy(i32 amount) {\n    public i32 Amount = amount;\n\
    public static Energy operator +(Energy a, Energy b) => new Energy(a.Amount + b.Amount);\n\
    public static Energy operator -(Energy a) => new Energy(-a.Amount);\n\
    public static bool operator ==(Energy a, Energy b) => a.Amount == b.Amount;\n\
    public static bool operator !=(Energy a, Energy b) => a.Amount != b.Amount;\n\
    public static implicit operator Energy(i32 amount) => new Energy(amount);\n\
    public static explicit operator i32(Energy e) => e.Amount;\n}\n";

#[test]
fn a_types_operators_are_its_own() {
    let fine = format!(
        "{ENERGY}Energy Sum(Energy a, Energy b) => a + b;\nEnergy Neg(Energy a) => -a;\n\
         bool Same(Energy a, Energy b) => a == b;\nEnergy Five() => 5;\ni32 Back(Energy e) => (i32)e;\n\
         Energy Twice(Energy e) => Sum(e, 3);\n"
    );
    assert!(codes(&fine).is_empty(), "{:?}", codes(&fine));
    // No `operator *`: two Energies don't multiply.
    assert_eq!(
        codes(&format!("{ENERGY}Energy F(Energy a, Energy b) => a * b;\n")),
        [script_problem::TYPE_MISMATCH]
    );
    // An explicit conversion isn't implicit.
    assert_eq!(
        codes(&format!("{ENERGY}i32 F(Energy e) => e;\n")),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn operators_are_declared_as_csharps() {
    let src = "public struct V(i32 x) {\n    public i32 X = x;\n\
               public static bool operator ==(V a, V b) => a.X == b.X;\n\
               public V operator -(V a) => a;\n\
               public static i32 operator +(i32 a, i32 b) => a;\n}\n";
    assert_eq!(
        codes(src),
        [
            script_problem::OPERATOR,
            script_problem::OPERATOR,
            script_problem::OPERATOR
        ]
    );
}

#[test]
fn methods_overload_by_their_parameters() {
    let ok = "class Scale {\n    public f64 Of(f64 x) => x;\n    public f64 Of(in Scale s) => 1.0;\n}\n\
              f64 F(Scale s) => s.Of(2.0) + s.Of(in s);\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    // The same parameters twice, as C#'s CS0111; a field isn't a method.
    for bad in [
        "class Scale {\n    public f64 Of(f64 x) => x;\n    public f64 Of(f64 y) => y;\n}\n",
        "class Scale {\n    public i32 N;\n    public void N() {}\n}\n",
    ] {
        assert_eq!(codes(bad), [script_problem::DUPLICATE], "{bad}");
    }
}

#[test]
fn bits_and_shifts_are_csharps() {
    let ok = "i32 F(i32 a, i32 b) => (a & b) | (a ^ ~b) << 2 >> 1;\n\
              bool G(bool a, bool b) => a & b | a ^ b;\n\
              i64 H(u8 x, i64 y) => x & 0xF | y;\n\
              void N(List<List<i32>> xs) {}\n\
              void S() {\n    let mut x = 8;\n    x >>= 1;\n    x <<= 2;\n    x &= 3;\n    x |= 4;\n    x ^= 5;\n}\n\
              void T(u8 m) {\n    let mut b = 0u8;\n    b |= m;\n    b &= 1;\n}\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    for bad in [
        "f64 F(f64 a) => a & 1;\n",
        "i32 G(i32 a, i64 n) => a << n;\n",
        "bool H(bool b) => ~b;\n",
        "i32 K(i32 a, bool b) => a | b;\n",
    ] {
        assert_eq!(codes(bad), [script_problem::TYPE_MISMATCH], "{bad}");
    }
}

#[test]
fn steps_change_a_place_that_may_change() {
    let ok =
        "void F() {\n    let mut i = 0;\n    i++;\n    ++i;\n    i--;\n    let j = i++ + --i;\n}\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    assert_eq!(
        codes("void G() {\n    let i = 0;\n    i++;\n}\n"),
        [script_problem::ASSIGN_TO_CONSTANT]
    );
    assert_eq!(
        codes("void H(string s) {\n    s++;\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
}

#[test]
fn bits_steps_and_assignments_use_a_types_operators() {
    let src = "public struct Mask(i32 bits) {\n    public i32 Bits = bits;\n\
               public static Mask operator &(Mask a, Mask b) => new Mask(a.Bits & b.Bits);\n\
               public static Mask operator <<(Mask a, i32 n) => new Mask(a.Bits << n);\n\
               public static Mask operator >>(Mask a, i32 n) => new Mask(a.Bits >> n);\n\
               public static Mask operator ~(Mask a) => new Mask(~a.Bits);\n\
               public static Mask operator ++(Mask a) => new Mask(a.Bits + 1);\n}\n\
               Mask F(Mask a, Mask b) {\n    let mut m = ~(a & b) << 1 >> 2;\n    m++;\n    m &= a;\n    return m;\n}\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
    // No `operator |`: two masks don't `|`; nor `+=`.
    let mask = &src[..src.find("Mask F").unwrap()];
    let bad = format!(
        "{mask}Mask G(Mask a) => a | a;\nvoid H(Mask a) {{\n    let mut m = a;\n    m += a;\n}}\n"
    );
    assert_eq!(
        codes(&bad),
        [script_problem::TYPE_MISMATCH, script_problem::TYPE_MISMATCH]
    );
}

/// `Text` is Yog's: written by its name, `Text.Of("key")` one,
/// `.With(a)` one with its arguments, a `string` one by its implicit
/// conversion; it isn't a `string`. `t"key"` is no literal.
#[test]
fn text_is_yogs() {
    let ok = "Text Title() => Text.Of(\"m.title\");\nText Full(i32 n) => Text.Of(\"m.full\").With(n, \"x\");\nText Words() => \"plain\";\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    assert_eq!(
        codes("string S() => Text.Of(\"m.title\");\n"),
        [script_problem::TYPE_MISMATCH]
    );
    assert_eq!(
        codes("Text T() => t\"m.title\";\n"),
        [script_problem::EXPECTED]
    );
}

/// `params T[] rest`, as C#'s: the arguments past the others go in it,
/// or an array of them does; each of them a `T`.
#[test]
fn params_take_the_rest() {
    let ok = "i32 Count(string f, params i32[] xs) => xs.Length;\n\
              i32 A() => Count(\"x\");\ni32 B() => Count(\"x\", 1, 2, 3);\ni32 C() => Count(\"x\", new i32[] { 1, 2 });\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    assert_eq!(
        codes("i32 Count(params i32[] xs) => xs.Length;\ni32 A() => Count(1, \"two\");\n"),
        [script_problem::TYPE_MISMATCH]
    );
}

/// A `readonly` field is set by its type's constructors, as C#'s, and
/// nowhere else (a lambda in a constructor neither).
#[test]
fn readonly_fields_are_set_in_constructors() {
    let ok = "class Box {\n    private readonly i32 _size;\n    public Box(i32 size) { _size = size; }\n}\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    let bad =
        "class Box {\n    private readonly i32 _size;\n    public void Grow() { _size = 2; }\n}\n";
    assert_eq!(codes(bad), [script_problem::ASSIGN_TO_CONSTANT]);
}

/// `lock`, as C#'s over a `Lock<T>`: its value lent; no `await` inside.
#[test]
fn locks_lend_their_value() {
    let ok = "using System.Threading;\nvoid F(Lock<i32> l) {\n    lock (l, ref let n) { n += 1; }\n    lock (l) { }\n}\n";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    assert_eq!(
        codes("void F(i32 x) {\n    lock (x) { }\n}\n"),
        [script_problem::TYPE_MISMATCH]
    );
    let waits = "using System.Threading;\nusing System.Threading.Tasks;\nasync void F(Lock<i32> l) {\n    lock (l) { await Task.Yield(); }\n}\n";
    assert_eq!(codes(waits), [script_problem::AWAIT_OUTSIDE_ASYNC]);
}

#[test]
fn ordered_named_arguments_are_checked_and_select_overloads() {
    let source = "i32 Pair(i32 left, i32 right) => left * 10 + right; ";
    assert!(codes(&format!("{source} i32 Use() => Pair(left: 3, right: 5);")).is_empty());
    assert_eq!(
        codes(&format!("{source} i32 Use() => Pair(right: 5, left: 3);")),
        [script_problem::WRONG_ARGS]
    );
    assert_eq!(
        codes(&format!(
            "{source} i32 Use() => Pair(missing: 3, right: 5);"
        )),
        [script_problem::WRONG_ARGS]
    );
    assert_eq!(
        codes(&format!(
            "{source} i32 Use() => Pair(left: true, right: 5);"
        )),
        [script_problem::TYPE_MISMATCH]
    );
    let overloads = "i32 Read(i32 value) => value; i32 Read(i32 first, i32 second) => first + second; i32 Use() => Read(first: 1, second: 2);";
    assert!(codes(overloads).is_empty());
}

#[test]
fn a_pattern_cannot_borrow_a_case_from_another_enum() {
    let source = "enum Mode { Idle, Full } enum Other { Idle, Full } bool Has(Mode mode) => mode is Other.Idle;";
    assert_eq!(codes(source), [script_problem::UNKNOWN_MEMBER]);
}

#[test]
fn event_subscription_does_not_make_readonly_delegate_fields_writable() {
    use yog_script_analyze::check;
    for (body, expected) in [
        (
            "public readonly Action Callback = () => {}; public readonly void Bad() { Callback += () => {}; }",
            "read-only",
        ),
        (
            "public event Action Changed; public readonly void Bad() { Changed = () => {}; }",
            "cannot be assigned",
        ),
    ] {
        let source = format!("public readonly class Events {{ {body} }}");
        let errors: Vec<_> = check("Events.ys", &source)
            .problems
            .into_iter()
            .filter(|p| p.is_error())
            .collect();
        assert!(
            errors.iter().any(|p| p.message.contains(expected)),
            "{errors:#?}"
        );
    }
    let source = "public readonly class Events { public event Action Changed; public readonly void Subscribe() { Changed += () => {}; } }";
    let errors: Vec<_> = check("Events.ys", source)
        .problems
        .into_iter()
        .filter(|p| p.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn private_set_is_lexical_and_cannot_be_bypassed() {
    let valid = r#"
        public class Account {
            public i32 Balance { get; private set; } = 1;
            public Account(i32 value) { Balance = value; }
            public void Deposit(i32 value) { this.Balance += value; }
            public readonly i32 Read() => Balance;
        }
        i32 Read(in Account account) => account.Balance;
    "#;
    assert!(codes(valid).is_empty(), "{:?}", codes(valid));
    let owner = "public class Account { public i32 Balance { get; private set; } = 1; }";
    for outside in [
        "void Write(Account account) { account.Balance = 3; }",
        "void Write(Account account) { account.Balance += 3; }",
        "void Write(Account account) { account.Balance++; }",
        "Account Create() => new Account() { Balance = 3 };",
        "public class Derived : Account { public void Write() { Balance = 3; } }",
        "void Write(ref i32 value) { value = 3; } void Mutate(Account account) { Write(ref account.Balance); }",
        "void Write<T>(T account) where T : Account { account.Balance = 3; }",
        "extend Account { public void Write() { Balance = 3; } }",
    ] {
        let checked = check("A.ys", &format!("{owner}\n{outside}"));
        assert!(
            checked
                .problems
                .iter()
                .any(|d| d.is_error() && d.message.contains("private set")),
            "{outside}: {:#?}",
            checked.problems
        );
    }
    for invalid in [
        "public interface I { i32 Balance { get; private set; } }",
        "public class Account { public static i32 Balance { get; private set; } }",
        "public class Account { public i32 Balance { private set; } }",
        "public interface I { i32 Balance { get; set; } } public class Account : I { public i32 Balance { get; private set; } }",
    ] {
        assert!(!codes(invalid).is_empty(), "{invalid}");
    }
}

#[test]
fn explicit_generic_arity_is_preserved_when_params_are_expanded() {
    let source = "public sealed class C { public static i32 Pick(params i32[] values) => 0; public static string Pick<T>(params T[] values) => \"generic\"; public static string Run() => Pick<i32>(); }";
    assert!(codes(source).is_empty(), "{:?}", codes(source));
    let wrong = source.replace("Pick<i32>()", "Pick<i32, i32>()");
    assert!(!codes(&wrong).is_empty());
}

#[test]
fn public_nested_resource_types_are_resolved_without_guessing_other_types() {
    let legal = r#"public static class Res {
        public static class Strings { public static string Title => "a.b"; }
    }
    string Run() => Res.Strings.Title;"#;
    let checked = yog_script_analyze::check("T.ys", legal);
    assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
    for invalid in [
        r#"public class Res {}
        public class Strings { public static string Title => "a"; }
        string Run() => Res.Strings.Title;"#,
        r#"public class Res { private class Strings { public static string Title => "a"; } }
        string Run() => Res.Strings.Title;"#,
        r#"public class Res { public class Strings { public static string Title => "a"; } }
        public class Other { public class Strings { public static string Title => "b"; } }
        string Run() => Res.Strings.Title;"#,
    ] {
        let checked = yog_script_analyze::check("T.ys", invalid);
        assert!(
            checked.problems.iter().any(|p| p.is_error()),
            "{:#?}",
            checked.problems
        );
    }
}

#[test]
fn closed_generic_bases_are_independent_conversion_targets() {
    for bases in ["ILeft, IRight, ITwin", "IRight, ITwin, ILeft"] {
        let src = format!(
            "interface IBase<T> {{ T Read(); }}\n\
             interface ILeft : IBase<i32> {{}}\n\
             interface IRight : IBase<string> {{}}\n\
             interface ITwin : IBase<i32> {{}}\n\
             interface IBoth : {bases} {{}}\n\
             i32 Number(IBoth value) {{ IBase<i32> view = move value; return view.Read(); }}\n\
             string Text(IBoth value) {{ IBase<string> view = move value; return view.Read(); }}\n"
        );
        assert!(
            codes(&src).is_empty(),
            "{bases}: {:?}",
            check("A.ys", &src).problems
        );
    }
}

#[test]
fn expanding_generic_inheritance_does_not_create_new_conversion_targets() {
    let source = "interface IRecursive<T> : IRecursive<List<T>> {}\n\
                  void F(IRecursive<i32> value) { IRecursive<List<i32>> target = move value; }\n";
    assert!(
        codes(source).contains(&script_problem::TYPE_MISMATCH.to_string()),
        "{:?}",
        check("A.ys", source).problems
    );
}

#[test]
fn generic_calls_resolve_closed_interface_views_without_guessing() {
    for bases in ["ILeft, IRight", "IRight, ILeft"] {
        let types = format!(
            "interface IBase<T> {{ T Read(); }}\n\
             interface ILeft : IBase<i32> {{}}\n\
             interface IRight : IBase<string> {{}}\n\
             interface IBoth : {bases} {{}}\n\
             static T Read<T>(IBase<T> value) => value.Read();\n\
             static string Fixed(IBase<string> value) => value.Read();\n\
             static T With<T>(IBase<T> value, T other) => other;\n\
             static T Before<T>(T other, IBase<T> value) => other;\n"
        );
        let valid = format!(
            "{types}i32 Number(IBoth value) => Read<i32>(move value);\n\
             string Text(IBoth value) => Read<string>(move value);\n\
             string Direct(IBoth value) => Fixed(move value);\n\
             string Viewed(IBoth value) {{ IBase<string> view = move value; return Read(move view); }}\n\
             string Together(IBoth value) => With(move value, \"x\");\n\
             string Reversed(IBoth value) => Before(\"x\", move value);\n"
        );
        assert!(
            codes(&valid).is_empty(),
            "{bases}: {:#?}",
            check("A.ys", &valid).problems
        );
        let graph = yog_script_analyze::checked_calls("A.ys", &valid, Default::default());
        let targets = graph
            .calls
            .iter()
            .filter(|call| call.span.start as usize >= types.len())
            .map(|call| call.target.spelling.as_str())
            .collect::<Vec<_>>();
        assert_eq!(targets, ["Read", "Read", "Fixed", "Read", "With", "Before"]);
        let incompatible = format!("{types}void Wrong(IBoth value) {{ With(move value, true); }}");
        assert!(
            codes(&incompatible).contains(&script_problem::TYPE_MISMATCH.to_string()),
            "{bases}: {:#?}",
            check("A.ys", &incompatible).problems
        );
        let ambiguous = format!("{types}void Ambiguous(IBoth value) {{ Read(move value); }}");
        assert!(
            codes(&ambiguous).contains(&script_problem::TYPE_MISMATCH.to_string()),
            "{bases}: {:#?}",
            check("A.ys", &ambiguous).problems
        );
    }
}

#[test]
fn same_closed_interface_diamond_is_not_ambiguous_for_generic_calls() {
    let source = "interface IBase<T> { T Read(); }\n\
                  interface ILeft : IBase<i32> {}\n\
                  interface IRight : IBase<i32> {}\n\
                  interface IBoth : ILeft, IRight {}\n\
                  static T Read<T>(IBase<T> value) => value.Read();\n\
                  i32 Number(IBoth value) => Read(move value);";
    assert!(
        codes(source).is_empty(),
        "{:#?}",
        check("A.ys", source).problems
    );
    let graph = yog_script_analyze::checked_calls("A.ys", source, Default::default());
    assert!(graph.calls.iter().any(|call| call.target.spelling == "Read"
        && call.span.start as usize >= source.find("i32 Number").unwrap()));
}

/// Interface contracts are distinct slots even when their signatures coincide.
#[test]
fn short_implementation_binds_the_last_unclaimed_interface_slot() {
    let interfaces = "interface IA { i32 Read(i32 value); }\n\
                      interface IB { i32 Read(i32 value); }\n\
                      interface IC { i32 Read(i32 value); }\n";
    for bases in ["IA, IB, IC", "IC, IA, IB", "IB, IC, IA"] {
        let prefix = format!("{interfaces}class Sample : {bases} {{");
        for body in [
            "i32 IA.Read(i32 value) => 1; i32 IB.Read(i32 value) => 2; public i32 Read(i32 value) => 3;",
            "public i32 Read(i32 value) => 3; i32 IB.Read(i32 value) => 2; i32 IA.Read(i32 value) => 1;",
            "i32 IA.Read(i32 value) => 1; i32 IB.Read(i32 value) => 2; i32 IC.Read(i32 value) => 3;",
        ] {
            let source = format!("{prefix} {body} }}");
            assert!(
                codes(&source).is_empty(),
                "{bases}: {:#?}",
                check("A.ys", &source).problems
            );
        }
        let ambiguous =
            format!("{prefix} i32 IA.Read(i32 value) => 1; public i32 Read(i32 value) => 3; }}");
        assert!(
            codes(&ambiguous)
                .iter()
                .any(|code| code == script_problem::INHERIT),
            "{bases}: {:#?}",
            check("A.ys", &ambiguous).problems
        );
    }
}

#[test]
fn interface_aliases_also_resolve_closed_library_contracts() {
    let interfaces = "interface IStop { void Dispose(); }\n";
    for bases in ["System.IDisposable, IStop", "IStop, System.IDisposable"] {
        let prefix = format!("{interfaces}class Sample : {bases} {{");
        for body in [
            "void IStop.Dispose() {} public void Dispose() {}",
            "void System.IDisposable.Dispose() {} public void Dispose() {}",
            "void IStop.Dispose() {} void System.IDisposable.Dispose() {}",
        ] {
            let source = format!("{prefix} {body} }}");
            assert!(
                codes(&source).is_empty(),
                "{bases}: {:#?}",
                check("A.ys", &source).problems
            );
        }
        let ambiguous = format!("{prefix} public void Dispose() {{}} }}");
        assert!(
            codes(&ambiguous)
                .iter()
                .any(|code| code == script_problem::INHERIT),
            "{bases}: {:#?}",
            check("A.ys", &ambiguous).problems
        );
    }
}

#[test]
fn checked_interface_methods_keep_the_qualified_slot_even_for_a_short_alias() {
    use yog_script_analyze::{Type, ast::Pass};
    for bases in ["IA, IB, IC", "IC, IB, IA"] {
        let source = format!(
            r#"
            namespace Example.Contracts;
            interface IA {{ i32 Read(ref i32 arg); }}
            interface IB {{ i32 Read(ref i32 arg); }}
            interface IC {{ i32 Read(ref i32 arg); }}
            class Sample : {bases} {{
                i32 IA.Read(ref i32 arg) => arg + 1;
                public i32 Read(ref i32 arg) => arg + 3;
                i32 IB.Read(ref i32 arg) => arg + 2;
            }}
            interface IValue<T> {{ T Read(); }}
            class ValueReaderFixture : IValue<i32> {{ public i32 Read() => 5; }}
        "#
        );
        let checked = check("A.ys", &source);
        assert!(checked.problems.is_empty(), "{:#?}", checked.problems);
        for (index, interface) in ["IA", "IC", "IB"].into_iter().enumerate() {
            let slot = checked.types.interface_method("Sample", 0, index).unwrap();
            assert_eq!(
                slot.declaring_interface,
                Type::own(format!("Example.Contracts.{interface}"))
            );
            assert_eq!(slot.passes, [Some(Pass::Ref)]);
            assert_eq!(slot.parameters, [Type::I32]);
            assert_eq!(slot.result, Type::I32);
            assert_eq!(Some(slot), checked.types.interface_method(interface, 0, 0));
        }
        let slot = checked
            .types
            .interface_method("ValueReaderFixture", 0, 0)
            .unwrap();
        assert_eq!(
            slot.declaring_interface,
            Type::Own("Example.Contracts.IValue".into(), vec![Type::I32])
        );
        assert_eq!(slot.result, Type::I32);
    }
}

#[test]
fn same_name_does_not_implement_an_interface_with_a_different_signature() {
    for source in [
        "interface IA { i32 Read(i32 arg); } class Sample : IA { public string Read(i32 arg) => \"x\"; }",
        "interface IA { i32 Read(i32 arg); } class Sample : IA { public i32 Read(string arg) => 1; }",
        "interface IA { i32 Read(ref i32 arg); } class Sample : IA { public i32 Read(i32 arg) => arg; }",
        "interface IA<T> { i32 Read(T arg); } class Sample : IA<i32> { i32 IA<string>.Read(string arg) => 1; }",
    ] {
        let checked = check("A.ys", source);
        assert!(
            codes(source).contains(&script_problem::INHERIT.to_string()),
            "{source}: {:#?}",
            checked.problems
        );
        assert!(checked.types.interface_method("Sample", 0, 0).is_none());
    }
}

#[test]
fn readonly_nominal_loan_sites_keep_canonical_contract_and_binding_identity() {
    use yog_script_analyze::Type;
    let source = r#"
        namespace Example.Contracts;
        public interface ITarget<T> { readonly T Read(); }
        public interface IUse { i32 Add(in ITarget<i32> target, i32 seed); }
        public sealed class Target : ITarget<i32> { public readonly i32 Read() => 5; }
        public sealed class Reader {
            public static i32 Run(ref IUse receiver) {
                let a = new Target();
                let b = new Target();
                let first = receiver.Add(in a, 2);
                let second = receiver.Add(in a, 3);
                return first + second + receiver.Add(in b, 4);
            }
        }
    "#;
    let result = check("Loan.ys", source);
    assert!(result.problems.is_empty(), "{:#?}", result.problems);
    let loans = result.types.interface_loans();
    assert_eq!(loans.len(), 3, "{loans:#?}");
    for loan in loans {
        assert_eq!(loan.actual, Type::own("Example.Contracts.Target"));
        assert_eq!(
            loan.contract,
            Type::Own("Example.Contracts.ITarget".into(), vec![Type::I32])
        );
        assert_eq!(loan.callee, Type::own("Example.Contracts.IUse"));
    }
    assert_eq!(loans[0].binding, loans[1].binding);
    assert_ne!(loans[0].binding, loans[2].binding);
}

#[test]
fn resolved_methods_preserve_declared_parameter_passes() {
    use yog_script_analyze::ast::Pass;

    let source = r#"
struct Point(i32 x) {
    public i32 X = x;
    public readonly i32 Distance(in Point p) => X - p.X;
    public readonly void Into(ref Point p) { p = this; }
    public static i32 Select(i32 x) => x;
    public static i32 Select(in Point p) => p.X;
}
mod Example {
    public static i32 Run() {
        let first = new Point(2);
        let mut second = new Point(3);
        first.Into(ref second);
        return first.Distance(second) + Point.Select(2) + Point.Select(in first);
    }
}
"#;
    let checked = check("Example.ys", source);
    assert!(
        !checked.problems.iter().any(yog_data::Diagnostic::is_error),
        "{:#?}",
        checked.problems
    );
    let mut modes: Vec<_> = checked
        .types
        .method_uses()
        .filter(|m| m.owner.as_deref() == Some("Point"))
        .map(|m| (m.name.as_str(), m.overload, m.parameter_passes.clone()))
        .collect();
    modes.sort_by_key(|m| (m.0, m.1));
    assert_eq!(
        modes,
        [
            ("Distance", 0, vec![Some(Pass::In)]),
            ("Into", 0, vec![Some(Pass::Ref)]),
            ("Select", 0, vec![None]),
            ("Select", 1, vec![Some(Pass::In)]),
        ]
    );
}

#[test]
fn inherited_generic_contract_retains_pass_mode_and_bound_type() {
    use yog_script_analyze::{Type, ast::Pass};

    let source = r#"
struct Point(i32 x) { public i32 X = x; }
interface IStore<T> { readonly i32 Read(in T value); }
interface IPointStore : IStore<Point> {}
mod Example {
    public static i32 Run(in IPointStore store, in Point value) => store.Read(in value);
}
"#;
    let checked = check("Example.ys", source);
    assert!(
        !checked.problems.iter().any(yog_data::Diagnostic::is_error),
        "{:#?}",
        checked.problems
    );
    let used = checked
        .types
        .method_uses()
        .find(|m| m.name == "Read")
        .expect("checked inherited call");
    assert_eq!(used.owner.as_deref(), Some("IStore"));
    assert_eq!(used.owner_arity, 1);
    assert_eq!(used.parameter_passes, [Some(Pass::In)]);
    assert_eq!(used.params, [Type::Param("T".into())]);
    assert_eq!(used.taken, [Type::Own("Point".into(), vec![])]);
}

#[test]
fn closed_generic_value_copy_resolves_actual_storage_types() {
    let declarations = r#"
struct Position(i32 x) { public i32 X = x; }
class State { public i32 X = 0; }
readonly class Shared { public i32 X { get; } = 1; }
struct Holder<T>(T value) { public T Value = value; }
struct Phantom<T> { public i32 Tag = 0; }
"#;
    let bad = format!(
        "{declarations}void F(Holder<State> a, Holder<Holder<State>> b, Holder<List<i32>> c, Holder<i32[]> d, Holder<State?> e) {{ let x = a; let y = b; let z = c; let u = d; let v = e; }}"
    );
    assert_eq!(codes(&bad), vec![script_problem::PASS; 5]);
    let good = format!(
        "{declarations}void F(Holder<Position> a, Holder<Holder<Position>> b, Holder<Shared> c, Phantom<State> d, Holder<State> owned) {{ let x = a; let y = b; let z = c; let u = d; let v = move owned; }}"
    );
    assert!(codes(&good).is_empty(), "{:?}", codes(&good));
}

#[test]
fn value_copy_uses_the_declaring_files_aliases() {
    use yog_script_analyze::{Env, check_in, declarations};
    let contract = r#"
using Payload = Probe.State;
namespace Probe;
public class State {}
public readonly class Shared {}
public struct Envelope<T> {
    public T Value;
    public Payload Reference = new State();
}
"#;
    let declarations = declarations("Contract.ys", contract, Env::default());
    let siblings = &[declarations.as_slice()];
    let env = Env {
        others: siblings,
        ..Env::default()
    };
    let source = r#"
using Payload = Probe.Shared;
namespace Caller;
void F(Probe.Envelope<i32> envelope) { let duplicate = envelope; }
"#;
    assert_eq!(
        codes_of(check_in("Caller.ys", source, env).problems),
        [script_problem::PASS]
    );
}

#[test]
fn authored_value_storage_does_not_inherit_library_namesakes() {
    // The library has a reference-owning DI Container; a local value type
    // must not acquire its private fields (nor their foreign diagnostics).
    let source = r#"
public struct Container(i32 x) { public i32 X = x; }
void F(Container input) { let duplicate = input; }
"#;
    assert!(codes(source).is_empty(), "{:?}", codes(source));
    let source = r#"
public struct Container<T>(T x) { public T X = x; }
public class Owned {}
void F(Container<Owned> input) { let duplicate = input; }
"#;
    assert_eq!(codes(source), [script_problem::PASS]);
}

#[test]
fn explicit_private_fields_follow_the_declaring_type() {
    let source = "public struct Counter(i32 value) { private i32 _value = value; public readonly i32 Read(in Counter other) => _value + other._value; }";
    assert!(codes(source).is_empty(), "{:?}", codes(source));
    for action in [
        "i32 Read(Counter counter) => counter._value;",
        "void Write() { let mut counter = new Counter(1); counter._value = 2; }",
    ] {
        let bad = format!("{source}\n{action}");
        assert_eq!(codes(&bad), [script_problem::UNKNOWN_MEMBER], "{bad}");
    }
    let shadowing = "class Base { private i32 Value = 1; } class Child : Base { public i32 Value = 2; } i32 Read(Child child) => child.Value;";
    assert_eq!(codes(shadowing), [script_problem::NAMING]); // Intentional private-field spelling.
    let generic = "struct Holder<T>(T value) { private T _value = value; public readonly T Read() => _value; } i32 Read(Holder<i32> holder) => holder._value;";
    assert_eq!(codes(generic), [script_problem::UNKNOWN_MEMBER]);
    let constrained = "class Base { private i32 _value = 1; } i32 Read<T>(T value) where T : Base => value._value;";
    assert_eq!(codes(constrained), [script_problem::UNKNOWN_MEMBER]);
}

#[test]
fn explicit_private_mod_fields_belong_to_the_mod() {
    let source = r#"
mod Lifecycle {
    private i32 _ticks = 0;
    Lifecycle() { _ticks = 1; }
    private void Advance() { this._ticks += 1; }
    public i32 Read() => _ticks;
}
"#;
    assert!(codes(source).is_empty(), "{:?}", codes(source));
    let outside = format!("{source} i32 Hidden(Lifecycle modState) => modState._ticks;");
    assert_eq!(codes(&outside), [script_problem::UNKNOWN_MEMBER]);
    let other =
        format!("{source} mod Other {{ i32 Hidden(Lifecycle modState) => modState._ticks; }}");
    assert_eq!(codes(&other), [script_problem::UNKNOWN_MEMBER]);
}

#[test]
fn explicit_private_fields_are_not_visible_through_import_aliases() {
    use yog_script_analyze::{Env, check_in, declarations};
    let contract = r#"
namespace Probe;
public struct Holder<T>(T value) {
    private T _value = value;
    public readonly T Read() => _value;
}
"#;
    let declarations = declarations("Contract.ys", contract, Env::default());
    let siblings = &[declarations.as_slice()];
    let env = Env {
        others: siblings,
        ..Env::default()
    };
    let source = r#"
using Container = Probe.Holder<i32>;
namespace Caller;
i32 Hidden(Container holder) => holder._value;
i32 Visible(Container holder) => holder.Read();
"#;
    let checked = check_in("Caller.ys", source, env);
    assert_eq!(
        codes_of(checked.problems.clone()),
        [script_problem::UNKNOWN_MEMBER],
        "{:#?}",
        checked.problems
    );
    assert!(
        checked.problems[0]
            .message
            .contains("private to its declaring type")
    );
}

#[test]
fn nested_types_share_their_lexically_enclosing_private_fields() {
    let source = r#"
class Outer {
    private i32 _value = 1;
    public class Nested {
        private i32 _number = 2;
        public readonly i32 Read(in Outer outer) => outer._value;
    }
    public readonly i32 Read(in Nested nested) => nested._number;
}
"#;
    assert!(codes(source).is_empty(), "{:?}", codes(source));
    let bad = format!("{source} i32 Hidden(Outer outer) => outer._value;");
    assert_eq!(codes(&bad), [script_problem::UNKNOWN_MEMBER]);
}

#[test]
fn readonly_struct_fields_are_not_mutable_through_an_exclusive_local() {
    let source = "public readonly struct Frozen(i32 value) { public i32 Value = value; }";
    for body in [
        "void Write() { let mut value = new Frozen(1); value.Value = 2; }",
        "void Set(ref i32 n) { n = 2; } void Write() { let mut value = new Frozen(1); Set(ref value.Value); }",
    ] {
        let bad = format!("{source} {body}");
        assert_eq!(codes(&bad), [script_problem::BORROW], "{bad}");
    }
    let valid = format!(
        "{source} void Replace(ref Frozen value) {{ value = new Frozen(2); }} void Run() {{ let mut value = new Frozen(1); Replace(ref value); }}"
    );
    assert!(codes(&valid).is_empty(), "{:?}", codes(&valid));
    let nested = "public struct InnerState(i32 n) { public i32 Number = n; public void Increment() { Number += 1; } } public readonly struct Frozen(InnerState value) { public InnerState Value = value; }";
    for body in [
        "void Write() { let mut value = new Frozen(new InnerState(1)); value.Value.Number = 2; }",
        "void Write() { let mut value = new Frozen(new InnerState(1)); value.Value.Increment(); }",
        "void Set(ref i32 n) { n = 2; } void Write() { let mut value = new Frozen(new InnerState(1)); Set(ref value.Value.Number); }",
    ] {
        let bad = format!("{nested} {body}");
        assert_eq!(codes(&bad), [script_problem::BORROW], "{bad}");
    }
    let ctor = "public readonly struct Frozen { public i32 Value; public Frozen(i32 value) { this.Value = value; } }";
    assert!(codes(ctor).is_empty(), "{:?}", codes(ctor));
}

#[test]
fn explicit_readonly_fields_protect_storage_not_referenced_objects() {
    let source = "public struct Point(i32 n) { public i32 X = n; public void Increment() { X += 1; } } public struct Holder(Point p) { public readonly Point Position = p; public i32 Count = 0; public void Change() { Count += 1; } }";
    for body in [
        "void Write() { let mut h = new Holder(new Point(1)); h.Position = new Point(2); }",
        "void Write() { let mut h = new Holder(new Point(1)); h.Position.X = 2; }",
        "void Write() { let mut h = new Holder(new Point(1)); h.Position.Increment(); }",
        "void Set(ref Point p) { p = new Point(2); } void Write() { let mut h = new Holder(new Point(1)); Set(ref h.Position); }",
    ] {
        let bad = format!("{source} {body}");
        assert_eq!(codes(&bad), [script_problem::BORROW], "{bad}");
    }
    let valid =
        format!("{source} void Run() {{ let mut h = new Holder(new Point(1)); h.Change(); }}");
    assert!(codes(&valid).is_empty(), "{:?}", codes(&valid));
    let ctor = "public struct Holder { public readonly i32 Value; public Holder(i32 value) { this.Value = value; } }";
    assert!(codes(ctor).is_empty(), "{:?}", codes(ctor));
    let method = "public struct Holder { public readonly i32 Value; public Holder(i32 value) { this.Value = value; } public void Change() { this.Value = 2; } }";
    assert_eq!(codes(method), [script_problem::BORROW]);
    let inherited = "public class Parent { public readonly i32 Value = 1; } public class Child : Parent { public Child() { this.Value = 2; } }";
    assert_eq!(codes(inherited), [script_problem::BORROW]);
    let deferred = "public struct Holder { public readonly i32 Value; public Holder(i32 value) { this.Value = value; Action later = () => { this.Value = 2; }; } }";
    assert_eq!(codes(deferred), [script_problem::BORROW]);
    let implicit_nested = "public struct Point(i32 n) { public i32 X = n; } public struct Holder(Point p) { public readonly Point Position = p; public void Change() { Position.X = 2; } }";
    assert_eq!(codes(implicit_nested), [script_problem::BORROW]);
    let reference = "public class Counter { public i32 Value = 0; public void Increment() { Value += 1; } } public class Holder { public readonly Counter State = new Counter(); public void Change() { this.State.Increment(); } }";
    assert!(codes(reference).is_empty(), "{:?}", codes(reference));
    let alias =
        format!("{reference} void Run() {{ let mut h = new Holder(); h.State = new Counter(); }}");
    assert_eq!(codes(&alias), [script_problem::BORROW]);
}
