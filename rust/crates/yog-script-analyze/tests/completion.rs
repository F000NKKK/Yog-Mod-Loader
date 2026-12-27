use yog_script_analyze::{SemanticKind, complete_locals};

#[test]
fn completes_earlier_bindings_and_parameters_but_not_siblings_or_future_names() {
    let source = r#"
i32 Calculate(i32 count) {
    let current = count;
    { let closed = current; }
    { let count = 1; return c; }
    let coming = 2;
    return current;
}
"#;
    let at = source.find("return c;").unwrap() + "return c".len();
    let result = complete_locals("Count.ys", source, at).unwrap();
    assert_eq!(
        result
            .names
            .iter()
            .map(|x| (x.spelling.as_str(), x.kind))
            .collect::<Vec<_>>(),
        [
            ("count", SemanticKind::Variable),
            ("current", SemanticKind::Variable)
        ],
    );
    assert_eq!(
        &source[result.range.start as usize..result.range.end as usize],
        "c"
    );
}

#[test]
fn replaces_the_whole_partial_word_and_works_before_a_missing_semicolon() {
    let source = "i32 Use(i32 value) { /* 🧪 */ return valOops }";
    let at = source.find("valOops").unwrap() + 3;
    let result = complete_locals("Usage.ys", source, at).unwrap();
    assert_eq!(result.names[0].spelling, "value");
    assert_eq!(
        &source[result.range.start as usize..result.range.end as usize],
        "valOops"
    );
}

#[test]
fn does_not_guess_in_comments_strings_member_names_or_declarations() {
    for (source, marker) in [
        ("i32 Use(i32 value) { /* val */ return value; }", "val */"),
        ("string Use(i32 value) => \"val\";", "val\""),
        ("i32 Use(i32 value) => value.val;", "val;"),
        ("i32 Use(i32 value) { let val = 1; return value; }", "val ="),
    ] {
        let at = source.find(marker).unwrap() + 3;
        assert!(
            complete_locals("Usage.ys", source, at).is_none(),
            "{source}"
        );
    }
}

fn member_names(
    source: &str,
    marker: &str,
    env: yog_script_analyze::Env<'_>,
) -> Option<yog_script_analyze::Completion> {
    let at = source.find(marker).unwrap() + marker.len();
    yog_script_analyze::complete_members_in("Usage.ys", source, at, env)
}

fn names(result: &yog_script_analyze::Completion) -> Vec<(&str, SemanticKind)> {
    result
        .names
        .iter()
        .map(|name| (name.spelling.as_str(), name.kind))
        .collect()
}

const READER: &str = r#"
namespace Example;
public class Buffer {
    public i32 Length;
    private i32 Secret;
}
public class Reader : Buffer {
    public i32 Count { get { return 1; } }
    public i32 ReadNext() => 0;
    public static Reader Create() => new Reader();
    public static i32 ReadDefault() => 0;
    public static i32 Both(i32 arg) => arg;
    public i32 Both() => 0;
    private static i32 Hidden() => 0;
}
public enum Mode { Fast, Safe }
"#;

#[test]
fn separates_static_and_instance_members_in_another_source() {
    let reader = yog_script_analyze::declarations("Reader.ys", READER, Default::default());
    let others = [reader.as_slice()];
    let env = yog_script_analyze::Env {
        others: &others,
        ..Default::default()
    };
    let static_use = "using Example; i32 Use() { return Reader. }";
    let statics = member_names(static_use, "Reader.", env).unwrap();
    assert_eq!(
        names(&statics),
        [
            ("Both", SemanticKind::Method),
            ("Create", SemanticKind::Method),
            ("ReadDefault", SemanticKind::Method),
        ]
    );
    let instance_use = "using Example; i32 Use(Reader reader) { return reader. }";
    let instance = member_names(instance_use, "reader.", env).unwrap();
    assert_eq!(
        names(&instance),
        [
            ("Both", SemanticKind::Method),
            ("Count", SemanticKind::Property),
            ("Equals", SemanticKind::Method),
            ("GetHashCode", SemanticKind::Method),
            ("GetType", SemanticKind::Method),
            ("Length", SemanticKind::Property),
            ("ReadNext", SemanticKind::Method),
            ("ToString", SemanticKind::Method),
        ],
    );
}

#[test]
fn completes_chained_receivers_and_replaces_mid_word_in_a_call() {
    let reader = yog_script_analyze::declarations("Reader.ys", READER, Default::default());
    let others = [reader.as_slice()];
    let env = yog_script_analyze::Env {
        others: &others,
        ..Default::default()
    };
    let source = "using Example; i32 Use() { /* 🧪 */ return Reader.Create().ReTypo(); }";
    let result = member_names(source, "().Re", env).unwrap();
    assert_eq!(names(&result), [("ReadNext", SemanticKind::Method)]);
    assert_eq!(
        &source[result.range.start as usize..result.range.end as usize],
        "ReTypo"
    );
}

#[test]
fn suggests_enum_variants_only_on_the_type_and_ignores_non_members() {
    let source = "enum Mode { Fast, Safe } Mode Use() { return Mode. }";
    let result = member_names(source, "Mode.", Default::default()).unwrap();
    assert_eq!(
        names(&result)
            .into_iter()
            .filter(|(_, kind)| *kind == SemanticKind::EnumVariant)
            .collect::<Vec<_>>(),
        [
            ("Fast", SemanticKind::EnumVariant),
            ("Safe", SemanticKind::EnumVariant),
        ]
    );
    let instance = "enum Mode { Fast, Safe } Mode Use(Mode mode) { return mode. }";
    assert!(
        member_names(instance, "mode.", Default::default())
            .unwrap()
            .names
            .iter()
            .all(|member| member.kind != SemanticKind::EnumVariant)
    );
    for (source, marker) in [
        ("i32 Use() { return missing. }", "missing."),
        ("void Flush() {} i32 Use() { return Flush(). }", "Flush()."),
        ("i32 Use(dynamic value) { return value. }", "value."),
        ("string Use() => \"reader.\";", "reader."),
        ("i32 Use() { /* reader. */ return 1; }", "reader."),
    ] {
        assert!(
            member_names(source, marker, Default::default()).is_none(),
            "{source}"
        );
    }
}

#[test]
fn completes_standard_yog_namespaces_services_handles_and_reply_fields() {
    for (source, marker, spelling, kind) in [
        ("void F() { Yog.Ch }", "Yog.Ch", "Chat", SemanticKind::Type),
        (
            "void F() { Yog.Chat.Bro }",
            "Chat.Bro",
            "Broadcast",
            SemanticKind::Method,
        ),
        (
            "void F() { Client.Con }",
            "Client.Con",
            "Control",
            SemanticKind::Type,
        ),
        (
            "void F() { Client.Control.Att }",
            "Control.Att",
            "Attack",
            SemanticKind::Method,
        ),
        (
            "void F() { Player.Jo }",
            "Player.Jo",
            "Join",
            SemanticKind::Property,
        ),
        (
            "void F(Player p) { p.Give }",
            "p.Give",
            "GiveItem",
            SemanticKind::Method,
        ),
        (
            "void F(Player p) { p.Info()?.Xp }",
            "?.Xp",
            "XpLevel",
            SemanticKind::Property,
        ),
    ] {
        let result =
            member_names(source, marker, Default::default()).unwrap_or_else(|| panic!("{source}"));
        assert!(
            names(&result).contains(&(spelling, kind)),
            "{source}: {:?}",
            result.names
        );
    }
    let alias = "using Y = Yog; void F() { Y.Chat.Bro; }";
    assert!(
        names(&member_names(alias, "Chat.Bro", Default::default()).unwrap())
            .contains(&("Broadcast", SemanticKind::Method))
    );
}

#[test]
fn does_not_offer_net_send_without_the_mod_declaring_server_messages() {
    let source = "void F() { Net.SendToS }";
    let search = |env| member_names(source, "Net.SendToS", env).unwrap();
    assert!(search(Default::default()).names.is_empty());
    assert_eq!(
        names(&search(yog_script_analyze::Env {
            to_server: true,
            ..Default::default()
        })),
        [("SendToServer", SemanticKind::Method)],
    );
}

#[test]
fn overload_candidates_keep_exact_documentation_and_source_metadata() {
    let source = r#"
i32 Use() => Reader.Re;
public class Reader {
    /// First **overload**.
    public static i32 Read(i32 value) => value;
    /// Second overload.
    public static i32 Read(i32 a, i32 b) => a+b;
    private static i32 Read(i32 a, i32 b, i32 c) => a+b+c;
    public i32 Read() => 0;
}
"#;
    let result = member_names(source, "Reader.Re", Default::default()).unwrap();
    let reads: Vec<_> = result
        .names
        .iter()
        .filter(|n| n.spelling == "Read")
        .collect();
    assert_eq!(reads.len(), 2);
    assert!(reads.iter().any(
        |n| n.documentation.as_deref() == Some("First **overload**.")
            && n.detail.as_deref() == Some("public static i32 Read(i32 value)")
            && n.label_suffix.as_deref() == Some("(i32 value)")
    ));
    assert!(
        reads
            .iter()
            .any(|n| n.documentation.as_deref() == Some("Second overload.")
                && n.detail.as_deref() == Some("public static i32 Read(i32 a, i32 b)")
                && n.label_suffix.as_deref() == Some("(i32 a, i32 b)"))
    );
}

#[test]
fn attributes_complete_from_resolved_types_and_recover_missing_bracket() {
    use yog_script_analyze::{Env, SemanticKind, complete_members_in};
    for suffix in ["] class X {}", " class X {}", ""] {
        let prefix =
            "using Yog.Native; class Plain {} class Marker(string text) : Attribute {} [Ser";
        let text = format!("{prefix}{suffix}");
        let result =
            complete_members_in("attributes.ys", &text, prefix.len(), Env::default()).unwrap();
        assert!(
            result.names.iter().any(|name| name.spelling == "Service"
                && name.kind == SemanticKind::Decorator
                && name.documentation.is_some()),
            "{result:?}"
        );
    }
    let prefix = "class NotAnAttribute {} class Mark(string address) : Attribute {} [";
    let text = format!("{prefix}] class X {{}}");
    let result = complete_members_in("attributes.ys", &text, prefix.len(), Env::default()).unwrap();
    assert!(result.names.iter().any(|name| name.spelling == "Mark"));
    assert!(
        !result
            .names
            .iter()
            .any(|name| name.spelling == "NotAnAttribute" || name.spelling == "Service")
    );
    let prefix = "i32 F(i32[] values) => values[";
    let text = format!("{prefix}0];");
    assert!(complete_members_in("array.ys", &text, prefix.len(), Env::default()).is_none());
}

#[test]
fn macro_completion_uses_scope_and_exact_invocation_edit() {
    use yog_script_analyze::{Env, SemanticKind, complete_expressions};
    for (tail, expected) in [("Sq;", "Square!"), ("Sq!(2);", "Square")] {
        let source = format!(
            "/// Macro docs.\nmacro Square {{ ($x:expr) => {{ $x * $x }}; }}\ni32 F() => {tail}"
        );
        let at = source.rfind("Sq").unwrap() + 2;
        let result = complete_expressions("macro.ys", &source, at, Env::default()).unwrap();
        let candidate = result
            .names
            .iter()
            .find(|n| n.spelling == expected)
            .unwrap();
        assert_eq!(candidate.kind, SemanticKind::Macro);
        assert_eq!(candidate.documentation.as_deref(), Some("Macro docs."));
        assert_eq!(
            &source[result.range.start as usize..result.range.end as usize],
            "Sq"
        );
    }
    let source = r#"string F() => """dbg!(3)""";"#;
    let at = source.find("dbg").unwrap() + 2;
    assert!(complete_expressions("macro.ys", source, at, Env::default()).is_none());
}

#[test]
fn local_function_completion_keeps_authored_forward_signatures_and_shadowing() {
    let source = r#"
i32 Compute(i32 wrong) => wrong;
i32 Outer() {
    /// Outer docs.
    i32 Compute(i32 value) => value;
    Func<i32> action = () => {
        /* 🧪 */ let result = CompTypo;
        /// Inner docs.
        i32 Compute(i32 left, i32 right) => left + right;
        return Compute(1, 2);
    };
    return CompAgain;
}
"#;
    for (marker, detail, doc, suffix) in [
        (
            "CompTypo",
            "i32 Compute(i32 left, i32 right)",
            "Inner docs.",
            "(i32 left, i32 right)",
        ),
        (
            "CompAgain",
            "i32 Compute(i32 value)",
            "Outer docs.",
            "(i32 value)",
        ),
    ] {
        let offset = source.find(marker).unwrap() + 4;
        let result = complete_locals("Local.ys", source, offset).unwrap();
        assert_eq!(names(&result), [("Compute", SemanticKind::Method)]);
        let candidate = &result.names[0];
        assert_eq!(candidate.detail.as_deref(), Some(detail));
        assert_eq!(candidate.documentation.as_deref(), Some(doc));
        assert_eq!(candidate.label_suffix.as_deref(), Some(suffix));
        let span = candidate.declaration.unwrap().header;
        assert_eq!(&source[span.start as usize..span.end as usize], detail);
        assert_eq!(
            &source[result.range.start as usize..result.range.end as usize],
            marker
        );
    }
}

#[test]
fn nanites_member_completion_uses_only_public_indexed_instance_methods() {
    use yog_script_analyze::{
        Env, complete_members_in,
        index::{Class, ClassIndex, Member, Side, access},
    };
    let member = |name: &str, desc: &str, access| Member {
        name: name.into(),
        desc: desc.into(),
        access,
    };
    let game = ClassIndex {
        mc: "1.21.1".into(),
        classes: vec![
            Class {
                name: "net/minecraft/world/entity/player/Player".into(),
                access: access::PUBLIC,
                side: Side::Shared,
                extends: Some("net/minecraft/world/entity/LivingEntity".into()),
                methods: vec![
                    member("setHealth", "(F)V", access::PUBLIC),
                    member("setHealth", "(I)V", access::PUBLIC),
                    member("setHidden", "()V", access::PRIVATE),
                    member("setStatic", "()V", access::PUBLIC | access::STATIC),
                    member("setSynthetic", "()V", access::PUBLIC | access::SYNTHETIC),
                    member("setInvalid", "broken", access::PUBLIC),
                ],
                ..Default::default()
            },
            Class {
                name: "net/minecraft/world/entity/LivingEntity".into(),
                access: access::PUBLIC,
                methods: vec![member("setAirSupply", "(I)V", access::PUBLIC)],
                ..Default::default()
            },
        ],
    };
    let source = r#"targets mc 1.21.1..1.21.1;
using Player = System.Game.World.Entity.Player.Player;
void Probe(Player player) { /* 🧪 */ player.SetOops; }
"#;
    let offset = source.find("SetOops").unwrap() + 3;
    let env = Env {
        game: Some(&game),
        ..Default::default()
    };
    let result = complete_members_in("Probe.yns", source, offset, env).unwrap();
    assert_eq!(
        names(&result),
        [
            ("SetAirSupply", SemanticKind::Method),
            ("SetHealth", SemanticKind::Method)
        ]
    );
    assert_eq!(
        &source[result.range.start as usize..result.range.end as usize],
        "SetOops"
    );
    assert!(
        result
            .names
            .iter()
            .all(|n| n.declaration.is_none() && n.call_parameters().is_none())
    );
    assert!(
        complete_members_in("Probe.ys", source, offset, env).is_none_or(|x| x.names.is_empty())
    );
    assert!(
        complete_members_in("Probe.yns", source, offset, Env::default())
            .is_none_or(|x| x.names.is_empty())
    );
}

#[test]
fn nanites_completion_resolves_readable_properties_without_shadowed_or_static_values() {
    use yog_script_analyze::{
        Env, complete_members_in,
        index::{Class, ClassIndex, Member, Side, access},
    };
    let m = |name: &str, desc: &str, access| Member {
        name: name.into(),
        desc: desc.into(),
        access,
    };
    let public = access::PUBLIC;
    let game = ClassIndex {
        mc: "1.21.1".into(),
        classes: vec![
            Class {
                name: "net/minecraft/world/entity/player/Player".into(),
                access: public,
                side: Side::Shared,
                extends: Some("net/minecraft/world/entity/LivingEntity".into()),
                methods: vec![
                    m("getHealth", "()F", public),
                    m("getHealth", "(I)F", public),
                    m("isAlive", "()Z", public),
                    m("level", "()Lnet/minecraft/world/level/Level;", public),
                    m("getHidden", "()I", access::PRIVATE),
                    m("getStatic", "()I", public | access::STATIC),
                    m("getSynthetic", "()I", public | access::SYNTHETIC),
                    m("getVoid", "()V", public),
                    m("getInvalid", "()Ibad", public),
                    m("getIndexed", "(I)I", public),
                    m("getShadowed", "()I", public | access::STATIC),
                    m("setHealth", "(F)V", public),
                ],
                fields: vec![
                    m("privateField", "I", access::PRIVATE),
                    m("shadowedField", "I", access::PRIVATE),
                    m("staticField", "I", public | access::STATIC),
                    m("syntheticField", "I", public | access::SYNTHETIC),
                    m("invalidField", "Iextra", public),
                    m("voidField", "[V", public),
                    m("health", "I", public),
                ],
                ..Default::default()
            },
            Class {
                name: "net/minecraft/world/entity/LivingEntity".into(),
                access: public,
                fields: vec![m("airSupply", "I", public), m("shadowedField", "I", public)],
                methods: vec![
                    m("getShadowed", "()I", public),
                    m("getAbsorptionAmount", "()F", public),
                ],
                ..Default::default()
            },
        ],
    };
    let source = r#"targets mc 1.21.1..1.21.1;
using Player = System.Game.World.Entity.Player.Player;
void Probe(Player player) { /* 🧪 */ player.X; }
"#;
    let offset = source.find("player.X").unwrap() + "player.".len();
    let result = complete_members_in(
        "Probe.yns",
        source,
        offset,
        Env {
            game: Some(&game),
            ..Default::default()
        },
    )
    .unwrap();
    let actual = names(&result);
    for expected in [
        "AbsorptionAmount",
        "AirSupply",
        "Health",
        "IsAlive",
        "Level",
    ] {
        assert!(
            actual.contains(&(expected, SemanticKind::Property)),
            "{actual:?}"
        );
    }
    for forbidden in [
        "Hidden",
        "Static",
        "Synthetic",
        "Void",
        "Invalid",
        "GetInvalid",
        "Indexed",
        "Shadowed",
        "PrivateField",
        "StaticField",
        "SyntheticField",
        "InvalidField",
        "VoidField",
        "ShadowedField",
    ] {
        assert!(
            !actual.iter().any(|(name, _)| *name == forbidden),
            "{actual:?}"
        );
    }
    assert!(actual.contains(&("GetHealth", SemanticKind::Method)));
    assert!(actual.contains(&("SetHealth", SemanticKind::Method)));
    assert_eq!(
        actual.iter().filter(|(name, _)| *name == "Health").count(),
        1
    );
    assert_eq!(
        actual.iter().filter(|(name, _)| *name == "IsAlive").count(),
        1
    );
    assert!(
        result
            .names
            .iter()
            .all(|n| n.declaration.is_none() && n.call_parameters().is_none())
    );
}
