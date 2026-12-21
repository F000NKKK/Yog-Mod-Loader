use yog_script_analyze::{Env, signature_help};

const DECLS: &str = r#"
i32 Pair(i32 left, i32 right) => left + right;
i32 Outer(i32 first, i32 middle, i32 last) => first + middle + last;
i32 Pick(i32 first, i32 second) => first + second;
i32 Pick(string first, i32 width) => width;
"#;

fn at(marked: &str) -> Option<(String, Option<usize>)> {
    let source = format!("{DECLS}{marked}");
    let cursor = source.find('⚑').unwrap();
    let source = source.replace('⚑', "");
    let help = signature_help("Args.ys", &source, cursor, Env::default())?;
    let signature = &help.signatures[help.active_signature];
    Some((signature.label.clone(), signature.active_parameter))
}

#[test]
fn nested_calls_own_only_their_own_commas() {
    assert_eq!(
        at("i32 Use() => Outer(Pair(1, ⚑2), 3, 4);"),
        Some(("i32 Pair(i32 left, i32 right)".into(), Some(1)))
    );
    assert_eq!(
        at("i32 Use() => Outer(Pair(1, 2), ⚑3, 4);"),
        Some(("i32 Outer(i32 first, i32 middle, i32 last)".into(), Some(1)))
    );
}

#[test]
fn known_prefix_selects_the_compatible_overload_even_without_the_next_expression() {
    assert_eq!(
        at(r#"i32 Use() => Pick("hello, world", ⚑);"#),
        Some(("i32 Pick(string first, i32 width)".into(), Some(1)))
    );
    assert_eq!(
        at(r#"i32 Use() => Pick("hello, world", ⚑;"#),
        Some(("i32 Pick(string first, i32 width)".into(), Some(1)))
    );
}

#[test]
fn declarations_and_unknown_methods_are_not_guessed() {
    assert_eq!(at("i32 Use(i32 ⚑value) => value;"), None);
    assert_eq!(at("i32 Use() => Missing(⚑);"), None);
}

#[test]
fn calls_within_an_interpolation_keep_their_own_argument() {
    assert_eq!(
        at(r#"string Use() => "result {Pair(1, ⚑2)}";"#),
        Some(("i32 Pair(i32 left, i32 right)".into(), Some(1)))
    );
}

#[test]
fn uses_a_method_declared_in_another_source() {
    use yog_script_analyze::declarations;

    let definitions = declarations(
        "Reader.ys",
        "public class Reader { public static i32 Read(i32 start, i32 count) => count; }",
        Env::default(),
    );
    let others = &[definitions.as_slice()];
    let source = "i32 Use() => Reader.Read(3, );";
    let cursor = source.find(", ").unwrap() + 2;
    let help = signature_help(
        "Usage.ys",
        source,
        cursor,
        Env {
            others,
            ..Env::default()
        },
    )
    .unwrap();
    let signature = &help.signatures[help.active_signature];
    assert_eq!(signature.label, "i32 Read(i32 start, i32 count)");
    assert_eq!(signature.active_parameter, Some(1));
}

#[test]
fn constructors_share_nesting_recovery_and_overload_applicability() {
    let source = r#"
class Box {
    public Box(i32 start, i32 count) {}
    public Box(string name, bool enabled) {}
}
i32 Pair(i32 left, i32 right) => left + right;
Box Construct() => new Box("a,b", );
Box Nested() => new Box(Pair(1, 2), 3);
"#;
    let lookup = |source: &str, marker: &str| {
        let cursor = source.find(marker).unwrap() + marker.len();
        let help = signature_help("Box.ys", source, cursor, Env::default()).unwrap();
        let signature = &help.signatures[help.active_signature];
        (signature.label.clone(), signature.active_parameter)
    };
    assert_eq!(
        lookup(source, r#"Box("a,b", "#),
        ("new Box(string name, bool enabled)".into(), Some(1)),
    );
    let grouped = source.replace(r#"new Box("a,b", );"#, r#"(new Box("a,b", ));"#);
    assert_eq!(
        lookup(&grouped, r#"Box("a,b", "#),
        ("new Box(string name, bool enabled)".into(), Some(1)),
    );
    let incomplete = source.replace(r#"Box("a,b", );"#, r#"Box("a,b", ;"#);
    assert_eq!(
        lookup(&incomplete, r#"Box("a,b", "#),
        ("new Box(string name, bool enabled)".into(), Some(1)),
    );
    assert_eq!(
        lookup(source, "Pair(1, "),
        ("i32 Pair(i32 left, i32 right)".into(), Some(1)),
    );
    assert_eq!(
        lookup(source, "Pair(1, 2), "),
        ("new Box(i32 start, i32 count)".into(), Some(1)),
    );
}

#[test]
fn primary_generic_constructor_displays_the_resolved_parameter_type() {
    let source =
        "class Box<T>(T value, i32 count) {}\nBox<string> Make() => new Box<string>(\"a\", );";
    let cursor = source.rfind(", ").unwrap() + 2;
    let help = signature_help("Box.ys", source, cursor, Env::default()).unwrap();
    let signature = &help.signatures[help.active_signature];
    assert_eq!(signature.label, "new Box<string>(string value, i32 count)");
    assert_eq!(signature.active_parameter, Some(1));
}

#[test]
fn named_argument_prefix_selects_the_compatible_overload() {
    assert_eq!(
        at(r#"i32 Use() => Pick(first: "hi", width: ⚑2);"#),
        Some(("i32 Pick(string first, i32 width)".into(), Some(1)))
    );
}
