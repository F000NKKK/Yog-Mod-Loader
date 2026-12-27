use yog_script_analyze::{Env, SemanticKind, declarations, semantic_tokens};

#[test]
fn variant_in_another_source_does_not_color_the_same_named_property() {
    let other = declarations(
        "Modes.ys",
        "enum Mode { Idle, Charging(i32 Rate) } class Battery { public i32 Charging = 0; }",
        Env::default(),
    );
    let src = "// Семантика\nMode Current() => Mode.Charging(2);\nMode DefaultMode() => Mode.Idle;\ni32 Power(Battery battery) => battery.Charging;";
    let env = Env {
        others: &[&other],
        ..Env::default()
    };
    let spans: Vec<_> = semantic_tokens("Usage.ys", src, env)
        .into_iter()
        .map(|t| {
            (
                t.span.start as usize,
                &src[t.span.start as usize..t.span.end as usize],
                t.kind,
            )
        })
        .collect();
    for (needle, name, role) in [
        ("Mode Current", "Mode", SemanticKind::Enum),
        ("Charging(2)", "Charging", SemanticKind::EnumVariant),
        ("Idle", "Idle", SemanticKind::EnumVariant),
        ("Charging;", "Charging", SemanticKind::Property),
        ("Mode.Charging", "Mode", SemanticKind::Enum),
        ("Mode.Idle", "Mode", SemanticKind::Enum),
    ] {
        let start = src.find(needle).expect("fixture must contain the name");
        assert!(spans.contains(&(start, name, role)), "{spans:#?}");
    }
}

#[test]
fn incomplete_source_still_highlights_enum_declarations_and_cases() {
    let src = "enum Mode { Idle, Charging(i32 Rate) }\ni32 Broken(";
    let tokens: Vec<_> = semantic_tokens("Modes.ys", src, Env::default())
        .into_iter()
        .map(|t| (&src[t.span.start as usize..t.span.end as usize], t.kind))
        .collect();
    assert!(
        tokens.contains(&("Mode", SemanticKind::Enum)),
        "{tokens:#?}"
    );
    assert!(
        tokens.contains(&("Idle", SemanticKind::EnumVariant)),
        "{tokens:#?}"
    );
    assert!(
        tokens.contains(&("Charging", SemanticKind::EnumVariant)),
        "{tokens:#?}"
    );
}

#[test]
fn jumps_to_each_lexically_resolved_parameter() {
    let source = "// 🧪 тест\ni32 Other(i32 value) => value;\ni32 Same(i32 value) => value;";
    let tokens = semantic_tokens("Bindings.ys", source, Env::default());
    let token_at = |offset: usize| {
        tokens
            .iter()
            .find(|t| t.span.start as usize == offset)
            .expect("fixture token")
    };
    for marker in ["Other(i32 value", "Same(i32 value"] {
        let start = source.find(marker).expect("fixture method");
        let use_at = start + source[start..].find("=> value").expect("fixture use") + 3;
        let declaration = start + marker.len() - "value".len();
        let target = token_at(use_at).definition.expect("resolved parameter");
        assert_eq!(target.start as usize, declaration);
        assert_eq!(&source[target.start as usize..target.end as usize], "value");
        assert_eq!(token_at(declaration).definition, None);
    }
}

#[test]
fn attaches_markdown_to_exact_declarations_without_guessing_an_overload() {
    let source = r#"/// **Modes** for the test.
enum Mode {
    /// An idle mode.
    Idle,
    /// Working.
    Active,
}
/// Adds one input.
///
/// ```ys
/// Add(1);
/// ```
[Obsolete("test")]
i32 Add(i32 n) => n;
/// Adds two inputs.
i32 Add(i32 n, i32 m) => n + m;
// Not a documentation comment.
i32 NoDocs() => 0;
i32 Call() => Add(1, 2);
"#;
    let tokens = semantic_tokens("Docs.ys", source, Env::default());
    let token = |marker: &str| {
        let start = source.find(marker).expect("fixture spelling");
        tokens
            .iter()
            .find(|t| t.span.start as usize == start)
            .expect("fixture token")
    };
    assert_eq!(
        token("Mode {").documentation.as_deref(),
        Some("**Modes** for the test.")
    );
    assert_eq!(
        token("Idle,").documentation.as_deref(),
        Some("An idle mode.")
    );
    assert_eq!(token("Active,").documentation.as_deref(), Some("Working."));
    assert_eq!(
        token("Add(i32 n)").documentation.as_deref(),
        Some("Adds one input.\n\n```ys\nAdd(1);\n```"),
    );
    assert_eq!(
        token("Add(i32 n,").documentation.as_deref(),
        Some("Adds two inputs.")
    );
    assert!(token("NoDocs()").documentation.is_none());
    assert!(token("Add(1, 2)").documentation.is_none());
    assert_eq!(
        token("Add(1, 2)").definition,
        Some(token("Add(i32 n,").span),
    );
}

#[test]
fn overloaded_members_navigate_to_the_checked_declaration() {
    let source = r#"
class Reader {
    public static i32 Read(i32 value) => value;
    /// Read a pair.
    public static i32 Read(i32 first, i32 second) => first + second;
}
i32 Use() => Reader.Read(3, 4);
i32 IncompleteCall() => Reader.Read(NotDefined, 4);
"#;
    let tokens = semantic_tokens("Local.ys", source, Env::default());
    let at = |marker| {
        let start = source.find(marker).unwrap();
        tokens
            .iter()
            .find(|t| t.span.start as usize == start)
            .unwrap()
    };
    assert_eq!(at("Read(3, 4)").definition, Some(at("Read(i32 first").span));
    let incomplete = source.find("Read(NotDefined").unwrap();
    assert!(
        !tokens
            .iter()
            .any(|t| t.span.start as usize == incomplete && t.definition.is_some())
    );
}

#[test]
fn external_method_does_not_navigate_to_a_same_spelling_at_the_same_offset() {
    let method = "public static i32 Read(i32 value) => value;";
    let other_source = format!("class Other {{ {method} }}");
    let source = format!("class Local {{ {method} }}\ni32 Use() => Other.Read(3);");
    assert_eq!(source.find("Read(i32"), other_source.find("Read(i32"));
    let other = declarations("Other.ys", &other_source, Env::default());
    let (diagnostics, tokens) = yog_script_analyze::check_with_semantics(
        "Local.ys",
        &source,
        Env {
            others: &[&other],
            ..Env::default()
        },
    );
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let call = source.find("Read(3)").unwrap();
    let token = tokens
        .iter()
        .find(|t| t.span.start as usize == call)
        .unwrap();
    assert!(token.definition.is_none());
    let target = token.project_definition.as_ref().unwrap();
    assert_eq!(target.source, 0);
    assert_eq!(target.documentation, None);
    assert_eq!(
        target.span.start as usize,
        other_source.find("Read(i32").unwrap()
    );
}

#[test]
fn an_extension_method_keeps_its_own_file_not_its_receivers_file() {
    let source = r#"
class Reader { public static i32 Read(i32 value) => value; }
i32 Local() => Reader.Read(3);
i32 External() => Reader.Read(3, 4);
"#;
    let unrelated = declarations("Unused.ys", "class Unused {}", Env::default());
    let other_source = "extend Reader {\n/// Adds **two** numbers.\npublic static i32 Read(i32 a, i32 b) => a + b;\n}";
    let other = declarations("Extra.ys", other_source, Env::default());
    let (diagnostics, tokens) = yog_script_analyze::check_with_semantics(
        "Reader.ys",
        source,
        Env {
            others: &[&unrelated, &other],
            ..Env::default()
        },
    );
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let find = |spelling| {
        let start = source.find(spelling).unwrap() as u32;
        tokens.iter().find(|t| t.span.start == start).unwrap()
    };
    assert_eq!(
        find("Read(3)").definition,
        Some(find("Read(i32 value").span)
    );
    let external = find("Read(3, 4)");
    assert!(external.definition.is_none());
    let target = external.project_definition.as_ref().unwrap();
    assert_eq!(target.source, 1);
    assert_eq!(
        target.documentation.as_deref(),
        Some("Adds **two** numbers.")
    );
    assert_eq!(
        target.span.start as usize,
        other_source.find("Read(i32").unwrap()
    );
}

#[test]
fn method_signature_excludes_docs_attributes_and_the_body() {
    let source = r#"
class Reader {
    /// A documented overload.
    [Obsolete("use another method")]
    public static i32 Read(
        i32 value = 2,
        i32 scale = 3
    ) => value * scale;
    public void Reset() {}
}
interface Source {
    i32 Size();
}
"#;
    let tokens = semantic_tokens("Reader.ys", source, Env::default());
    let signature = |name| {
        let start = source.find(name).unwrap() as u32;
        tokens
            .iter()
            .find(|token| token.span.start == start)
            .and_then(|token| token.signature.as_deref())
    };
    assert_eq!(
        signature("Read("),
        Some("public static i32 Read(\n        i32 value = 2,\n        i32 scale = 3\n    )")
    );
    assert_eq!(signature("Reset("), Some("public void Reset()"));
    assert_eq!(signature("Size("), Some("i32 Size()"));
}

#[test]
fn keeps_resolved_receiver_colors_during_an_unfinished_member_edit() {
    let other = declarations(
        "Reader.ys",
        "public class Reader { public static i32 Read() => 0; }",
        Env::default(),
    );
    let env = Env {
        others: &[&other],
        ..Env::default()
    };
    for (source, spelling, kind) in [
        (
            "// 🧪\ni32 F() { return Reader.; }",
            "Reader",
            SemanticKind::Type,
        ),
        ("i32 F() { return Reader. }", "Reader", SemanticKind::Type),
        (
            "i32 F(Reader Reader) { return Reader.; }",
            "Reader",
            SemanticKind::Parameter,
        ),
        (
            "i32 F(Reader value) { return value?.; }",
            "value",
            SemanticKind::Parameter,
        ),
    ] {
        let (diagnostics, tokens) =
            yog_script_analyze::check_with_semantics("Usage.ys", source, env);
        assert!(diagnostics.iter().any(|d| d.is_error()), "{source}");
        let at = source.rfind(spelling).unwrap();
        assert!(
            tokens.iter().any(|t| {
                t.span.start as usize == at
                    && t.span.end as usize == at + spelling.len()
                    && t.kind == kind
            }),
            "{source}: {tokens:#?}"
        );
    }
}

#[test]
fn documentation_keeps_markdown_indentation_and_hard_breaks_with_crlf() {
    let source = concat!(
        "/// Reads a value.  \r\n",
        "///\r\n",
        "/// ```ys\r\n",
        "/// i32 Sample() {\r\n",
        "/// \t    return Read(1);\r\n",
        "/// }\r\n",
        "/// ```\r\n",
        "i32 Read(i32 value) => value;\r\n",
    );
    let (problems, tokens) =
        yog_script_analyze::check_with_semantics("Read.ys", source, Default::default());
    assert!(problems.is_empty(), "{problems:?}");
    let documentation = tokens
        .iter()
        .find_map(|token| token.documentation.as_deref())
        .expect("declaration docs");
    assert_eq!(
        documentation,
        "Reads a value.  \n\n```ys\ni32 Sample() {\n\t    return Read(1);\n}\n```"
    );
}

#[test]
fn invalid_fieldless_enum_call_still_resolves_the_variant() {
    let source = "enum Reader { Read, Other } i32 Use() => Reader.Read(3);";
    let at = source.find(".Read").unwrap() + 1;
    let tokens = semantic_tokens("Invalid.ys", source, Env::default());
    let token = tokens.iter().find(|t| t.span.start as usize == at).unwrap();
    assert_eq!(token.kind, SemanticKind::EnumVariant);
    let diagnostics = yog_script_analyze::check("Invalid.ys", source).problems;
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("without parentheses"))
    );
}

#[test]
fn cross_source_types_and_members_use_the_checked_owner() {
    let declarations_src = "/// Battery modes.\nenum Mode { Idle, Charging(i32 Rate) }\nclass Battery {\n/// The current **power**.\npublic i32 Charging = 0;\n}";
    let sibling = declarations("Types.ys", declarations_src, Env::default());
    let source = "Mode Current() => Mode.Charging(2);\nMode DefaultMode() => Mode.Idle;\ni32 Power(Battery battery) => battery.Charging;";
    let (diagnostics, tokens) = yog_script_analyze::check_with_semantics(
        "Use.ys",
        source,
        Env {
            others: &[&sibling],
            ..Env::default()
        },
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let target_at = |marker: &str| {
        let start = source.find(marker).unwrap() as u32;
        let token = tokens.iter().find(|t| t.span.start == start).unwrap();
        (token.kind, token.project_definition.as_ref().unwrap())
    };
    for (marker, declaration, kind) in [
        ("Mode Current", "Mode {", SemanticKind::Enum),
        ("Mode.Charging", "Mode {", SemanticKind::Enum),
        ("Charging(2)", "Charging(i32", SemanticKind::EnumVariant),
        ("Mode.Idle", "Mode {", SemanticKind::Enum),
        ("Idle;", "Idle,", SemanticKind::EnumVariant),
        ("Battery battery", "Battery {", SemanticKind::Type),
        ("Charging;", "Charging = 0", SemanticKind::Property),
    ] {
        let (actual, target) = target_at(marker);
        assert_eq!(actual, kind, "{marker}");
        assert_eq!(target.source, 0);
        assert_eq!(
            target.span.start as usize,
            declarations_src.find(declaration).unwrap(),
            "{marker}"
        );
    }
    assert_eq!(
        target_at("Charging;").1.documentation.as_deref(),
        Some("The current **power**.")
    );
    assert_eq!(
        target_at("Mode Current").1.documentation.as_deref(),
        Some("Battery modes.")
    );
}

#[test]
fn written_type_identity_respects_arity_and_rejects_duplicate_declarations() {
    let left = declarations(
        "Left.ys",
        "class UniqueContainer {} class UniqueAmbiguous {}",
        Env::default(),
    );
    let right = declarations(
        "Right.ys",
        "class UniqueContainer<T> {} class UniqueAmbiguous {}",
        Env::default(),
    );
    let text = "UniqueContainer Plain(UniqueContainer input) => input;\nUniqueContainer<i32> Generic(UniqueContainer<i32> input) => input;\nUniqueAmbiguous Ambiguous(UniqueAmbiguous input) => input;";
    let tokens = semantic_tokens(
        "Use.ys",
        text,
        Env {
            others: &[&left, &right],
            ..Env::default()
        },
    );
    for (marker, expected) in [
        ("UniqueContainer Plain", Some(0)),
        ("UniqueContainer<i32> Generic", Some(1)),
        ("UniqueAmbiguous Ambiguous", None),
    ] {
        let start = text.find(marker).unwrap() as u32;
        let token = tokens.iter().find(|t| t.span.start == start).unwrap();
        assert_eq!(
            token.project_definition.as_ref().map(|d| d.source),
            expected,
            "{marker}"
        );
        assert!(token.definition.is_none());
    }
}

#[test]
fn inherited_members_and_local_shadowing_do_not_merge_identity() {
    let source = "class BaseGauge { public i32 Level = 0; }\nclass FuelGauge : BaseGauge { public i32 Read(i32 Level) => Level + this.Level; }\nclass OtherGauge { public i32 Level = 1; }";
    let sibling = declarations("Gauges.ys", source, Env::default());
    let usage =
        "i32 Fuel(FuelGauge gauge) => gauge.Level;\ni32 Other(OtherGauge gauge) => gauge.Level;";
    let tokens = semantic_tokens(
        "Use.ys",
        usage,
        Env {
            others: &[&sibling],
            ..Env::default()
        },
    );
    let meanings: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind == SemanticKind::Property)
        .map(|t| t.project_definition.as_ref().unwrap().span.start as usize)
        .collect();
    assert_eq!(
        meanings,
        vec![
            source.find("Level = 0").unwrap(),
            source.find("Level = 1").unwrap()
        ]
    );
    let local = semantic_tokens("Gauges.ys", source, Env::default());
    let at = |offset: usize| {
        local
            .iter()
            .find(|t| t.span.start as usize == offset)
            .unwrap()
    };
    let parameter = source.find("Level +").unwrap();
    assert_eq!(
        at(parameter).definition,
        Some(at(source.find("Level)").unwrap()).span)
    );
    let field = source.find("this.Level").unwrap() + "this.".len();
    assert_eq!(
        at(field).definition,
        Some(at(source.find("Level = 0").unwrap()).span)
    );
}

#[test]
fn explicit_static_receivers_select_their_exact_generic_arity() {
    let source = "namespace Example;\nclass Selector { public static i32 Read() => 0; }\nclass Selector<T> { public static i32 Read() => 1; }";
    let sibling = declarations("Types.ys", source, Env::default());
    let usage = "using Example;\ni32 Plain() => Selector.Read();\ni32 Generic() => Selector<i32>.Read();\ni32 Qualified() => Example.Selector<i32>.Read();\ni32 Broken() => Selector<i32, i32>.Read();";
    let (diagnostics, tokens) = yog_script_analyze::check_with_semantics(
        "Use.ys",
        usage,
        Env {
            others: &[&sibling],
            ..Env::default()
        },
    );
    let target_at = |offset: usize| {
        tokens
            .iter()
            .find(|t| t.span.start as usize == offset)
            .and_then(|t| t.project_definition.as_ref())
    };
    let plain = source.find("Selector {").unwrap();
    let generic = source.find("Selector<T>").unwrap();
    for (marker, expected) in [
        ("Selector.Read", plain),
        ("Selector<i32>.Read", generic),
        ("Example.Selector<i32>.Read", generic),
    ] {
        let at = usage.find(marker).unwrap()
            + if marker.starts_with("Example.") {
                "Example.".len()
            } else {
                0
            };
        assert_eq!(
            target_at(at).unwrap().span.start as usize,
            expected,
            "{marker}"
        );
    }
    let bad = usage.find("Selector<i32, i32>").unwrap();
    assert!(target_at(bad).is_none());
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.contains("2 type arguments")),
        "{diagnostics:?}"
    );
}

#[test]
fn generic_only_enum_receiver_is_an_enum_not_a_class() {
    let sibling = declarations(
        "Types.ys",
        "enum Choice<T> { Nothing, Some(T Value) }",
        Env::default(),
    );
    let usage = "Choice<i32> Value() => Choice<i32>.Nothing;";
    let tokens = semantic_tokens(
        "Use.ys",
        usage,
        Env {
            others: &[&sibling],
            ..Env::default()
        },
    );
    let receiver = usage.rfind("Choice").unwrap();
    let token = tokens
        .iter()
        .find(|t| t.span.start as usize == receiver)
        .unwrap();
    assert_eq!(token.kind, SemanticKind::Enum);
    assert!(token.project_definition.is_some());
}

#[test]
fn attributes_are_resolved_without_confusing_types_or_inventing_library_locations() {
    use yog_script_analyze::{Env, SemanticKind, declarations, semantic_tokens};
    let sibling =
        "namespace Project;\n/// Marker documentation.\nclass Marker(string name) : Attribute {}";
    let other = declarations("marker.ys", sibling, Env::default());
    let source = r#"using Project;
using Yog.Native;
class Plain {}
[Service("bus:call")]
static extern bool Call();
[Marker("name")]
class Marked {}
[Plain]
class Invalid {}
"#;
    let tokens = semantic_tokens(
        "attributes.ys",
        source,
        Env {
            others: &[&other],
            ..Env::default()
        },
    );
    let token = |name| {
        tokens.iter().find(|t| {
            t.kind == SemanticKind::Decorator
                && &source[t.span.start as usize..t.span.end as usize] == name
        })
    };
    let service = token("Service").unwrap();
    assert!(service.definition.is_none() && service.project_definition.is_none());
    assert!(
        service
            .documentation
            .as_ref()
            .unwrap()
            .contains("call on the bus")
    );
    let marker = token("Marker").unwrap();
    let target = marker.project_definition.as_ref().unwrap();
    assert_eq!(target.source, 0);
    assert_eq!(
        &sibling[target.span.start as usize..target.span.end as usize],
        "Marker"
    );
    assert_eq!(
        marker.documentation.as_deref(),
        Some("Marker documentation.")
    );
    assert!(token("Plain").is_none());
}

#[test]
fn macro_tokens_keep_authored_definitions_calls_and_builtin_docs_after_expansion() {
    use yog_script_analyze::{Env, SemanticKind, check_with_semantics};
    let text = r#"/// The real square.
macro Square { ($x:expr) => { $x * $x }; }
macro Wrap { ($x:expr) => { Square!($x) }; }
i32 Use() => Square!(3);
i32 Nested() => Wrap!(Square!(2));
i32 BuiltIn() => dbg!(3);
string Literal() => """Square!(3) dbg!(3)""";
// Square!(3) dbg!(3)
i32 Unknown() => missing!(3);
"#;
    let (diagnostics, tokens) = check_with_semantics("macro.ys", text, Env::default());
    let macros: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind == SemanticKind::Macro)
        .map(|t| (&text[t.span.start as usize..t.span.end as usize], t))
        .collect();
    assert_eq!(
        macros.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        [
            "Square", "Wrap", "Square", "Square", "Wrap", "Square", "dbg"
        ]
    );
    let square = macros[0].1;
    assert!(square.is_declaration);
    assert_eq!(square.documentation.as_deref(), Some("The real square."));
    for (_, token) in macros
        .iter()
        .filter(|(name, token)| *name == "Square" && !token.is_declaration)
    {
        assert_eq!(token.definition, Some(square.span));
    }
    let builtin = macros.last().unwrap().1;
    assert!(
        builtin
            .documentation
            .as_ref()
            .unwrap()
            .contains("Logs a value")
    );
    assert!(builtin.definition.is_none());
    assert!(diagnostics.iter().any(|d| d.is_error()));
}

#[test]
fn named_arguments_link_to_the_exact_parameter_of_the_resolved_overload() {
    let library = "namespace Example; public class Reader { public static i32 Read(i32 value) => value; public static i32 Read(i32 value, i32 other) => value+other; }";
    let other = declarations("Reader.ys", library, Env::default());
    let source = "using Example; i32 One() => Reader.Read(value: 1); i32 Two() => Reader.Read(value: 1, other: 2);";
    let env = Env {
        others: &[&other],
        ..Env::default()
    };
    let tokens = semantic_tokens("Caller.ys", source, env);
    let params: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind == SemanticKind::Parameter)
        .filter_map(|token| token.project_definition.as_ref())
        .map(|target| target.span.start as usize)
        .collect();
    let first = library.find("value)").unwrap();
    let second = library.find("value,").unwrap();
    let third = library.find("other)").unwrap();
    assert_eq!(params, [first, second, third]);
}

#[test]
fn explicit_and_static_lifetimes_have_correct_semantic_identity() {
    let source = "public static class Borrows { public static in 'a i32 First<'a>(in 'a List<i32> items) => items[0]; public static in 'static i32 Last(in 'static List<i32> items) => items[0]; public static char Letter() => 'a'; }";
    let tokens = semantic_tokens("Lifetimes.ys", source, Env::default());
    let lifetimes: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind == SemanticKind::Lifetime)
        .collect();
    let declaration = lifetimes
        .iter()
        .find(|token| token.is_declaration)
        .unwrap()
        .span;
    assert_eq!(lifetimes.len(), 5);
    for token in lifetimes {
        let text = &source[token.span.start as usize..token.span.end as usize];
        if text == "'static" {
            assert!(!token.is_declaration && token.definition.is_none());
        } else {
            assert_eq!(text, "'a");
            if !token.is_declaration {
                assert_eq!(token.definition, Some(declaration));
            }
        }
    }
}

#[test]
fn goto_targets_are_distinct_from_same_spelled_values_and_other_methods() {
    let source = "void First(i32 n) { let target = 1; goto target; target: if (n > target) { goto target; } }\nvoid Second() { target: goto target; }";
    let tokens = semantic_tokens("Demo.ys", source, Env::default());
    let labels: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind == SemanticKind::Label)
        .collect();
    assert_eq!(labels.len(), 5);
    assert_eq!(labels[0].definition, Some(labels[1].span));
    assert_eq!(labels[2].definition, Some(labels[1].span));
    assert_eq!(labels[4].definition, Some(labels[3].span));
    assert!(labels[1].is_declaration && labels[3].is_declaration);
}

#[test]
fn goto_completion_offers_only_labels_in_reach() {
    let source = "macro targetMacro { () => { 1 }; }\nvoid First() { let targetValue = 1; goto tar; target: { targetInner: ; } }\nvoid Second() { targetOther: ; }";
    let offset = source.find("goto tar").unwrap() + "goto tar".len();
    let result =
        yog_script_analyze::complete_expressions("Demo.ys", source, offset, Env::default())
            .unwrap();
    assert_eq!(result.names.len(), 1);
    assert_eq!(result.names[0].spelling, "target");
    assert_eq!(result.names[0].kind, SemanticKind::Label);
}

#[test]
fn attributes_survive_a_separate_broken_body_without_inventing_targets() {
    let sibling = "namespace Project;\n/// Custom marker docs.\nclass Marker : Attribute {}";
    let other = declarations("marker.ys", sibling, Env::default());
    let source = r#"using Project;
namespace Project.Work {
    [Marker]
    class Marked {}
    [Project.Marker]
    class Qualified {}
    [NotAnAttribute]
    class Invalid {}
    class NotAnAttribute {}
    bool Broken() { break; return true; }
}"#;
    let (diagnostics, tokens) = yog_script_analyze::check_with_semantics(
        "broken.ys",
        source,
        Env {
            others: &[&other],
            ..Env::default()
        },
    );
    assert!(!diagnostics.is_empty());
    let decorators: Vec<_> = tokens
        .iter()
        .filter(|token| token.kind == SemanticKind::Decorator)
        .collect();
    assert_eq!(decorators.len(), 2, "{decorators:?}");
    for token in decorators {
        assert_eq!(
            &source[token.span.start as usize..token.span.end as usize],
            "Marker"
        );
        assert_eq!(token.documentation.as_deref(), Some("Custom marker docs."));
        let target = token.project_definition.as_ref().unwrap();
        assert_eq!(target.source, 0);
        assert_eq!(
            &sibling[target.span.start as usize..target.span.end as usize],
            "Marker"
        );
    }
}

#[test]
fn accessor_keywords_and_backing_field_are_contextual() {
    let source = r#"public class Probe {
        public i32 Auto { get; set; }
        public i32 ReadOnly { get; init; }
        public i32 Value { get => field; set => field = value; }
        public i32 get = 1;
        public i32 Arrow => get;
        public i32 Use(i32 field) => field;
    }"#;
    let tokens = semantic_tokens("Probe.ys", source, Env::default());
    let keywords: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind == SemanticKind::Keyword)
        .map(|t| &source[t.span.start as usize..t.span.end as usize])
        .collect();
    assert_eq!(
        keywords,
        ["get", "set", "get", "init", "get", "field", "set", "field"],
        "{tokens:#?}"
    );
    assert!(
        tokens
            .iter()
            .filter(|t| t.kind == SemanticKind::Keyword)
            .all(|t| !t.is_declaration && t.definition.is_none() && t.project_definition.is_none())
    );
    let start = source.find("=> get;").unwrap() + 3;
    assert!(
        tokens
            .iter()
            .any(|t| t.span.start as usize == start && t.kind != SemanticKind::Keyword)
    );
}

#[test]
fn qualified_constants_remain_constants_across_files() {
    let declared = declarations(
        "Limits.ys",
        "public class Limits { public const i32 Count = 2; public static i32 Other = 3; }",
        Env::default(),
    );
    let source = "public i32 Read() => Limits.Count + Limits.Other;";
    let tokens = semantic_tokens(
        "Use.ys",
        source,
        Env {
            others: &[&declared],
            ..Env::default()
        },
    );
    let roles: Vec<_> = tokens
        .iter()
        .map(|t| (&source[t.span.start as usize..t.span.end as usize], t.kind))
        .collect();
    assert!(
        roles.contains(&("Count", SemanticKind::Constant)),
        "{roles:?}"
    );
    assert!(
        roles.contains(&("Other", SemanticKind::Property)),
        "{roles:?}"
    );
}

#[test]
fn async_iterator_keywords_preserve_contextual_identifiers() {
    let source = r#"using System.Threading.Tasks;
public sealed class Worker {
    public i32 Plain(i32 yield) => yield;
    public async IAsyncEnumerable<i32> Values() {
        let text = "async await yield";
        // async await yield
        yield return await Task.FromResult(5);
        yield break;
    }
    public async Task<i32> Read() {
        await foreach (let value in Values()) { return value; }
        return 0;
    }
}"#;
    let keywords: Vec<_> = semantic_tokens("Worker.ys", source, Env::default())
        .into_iter()
        .filter(|token| token.kind == SemanticKind::Keyword)
        .map(|token| &source[token.span.start as usize..token.span.end as usize])
        .collect();
    assert_eq!(keywords.iter().filter(|word| **word == "yield").count(), 2);
    assert_eq!(keywords.iter().filter(|word| **word == "async").count(), 2);
    assert_eq!(keywords.iter().filter(|word| **word == "await").count(), 2);
}

#[test]
fn channel_async_iteration_highlights_checked_reader_and_scalar_bindings() {
    let source = r#"using System.Threading.Channels;
using System.Threading.Tasks;
public sealed class Worker {
    public static async Task<i32> Sum(ChannelReader<i32> reader) {
        let mut total = 0;
        await foreach (let value in reader.ReadAllAsync()) {
            total += value;
        }
        return total;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let roles: Vec<_> = tokens
        .iter()
        .map(|t| (&source[t.span.start as usize..t.span.end as usize], t.kind))
        .collect();
    for (name, role) in [
        ("async", SemanticKind::Keyword),
        ("await", SemanticKind::Keyword),
        ("ReadAllAsync", SemanticKind::Method),
        ("reader", SemanticKind::Parameter),
        ("value", SemanticKind::Variable),
        ("total", SemanticKind::Variable),
    ] {
        assert!(roles.contains(&(name, role)), "{roles:#?}");
    }
    let library_call = tokens
        .iter()
        .find(|token| &source[token.span.start as usize..token.span.end as usize] == "ReadAllAsync")
        .unwrap();
    assert!(library_call.definition.is_none() && library_call.project_definition.is_none());
    let definition = tokens
        .iter()
        .find(|token| {
            &source[token.span.start as usize..token.span.end as usize] == "value"
                && token.is_declaration
        })
        .unwrap()
        .span;
    assert!(tokens.iter().any(|token| {
        &source[token.span.start as usize..token.span.end as usize] == "value"
            && token.definition == Some(definition)
    }));
}

#[test]
fn explicit_channel_binding_and_awaited_return_keep_semantic_references() {
    let source = r#"using System.Threading.Channels;
using System.Threading.Tasks;
using System.Threading;
public sealed class Worker {
    public static async Task<i32> First(ChannelReader<i32> reader, Task<i32> gate, CancellationToken token) {
        await foreach (i32 item in reader.ReadAllAsync(token)) {
            return item + await gate;
        }
        return 0;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let role = |name| {
        tokens.iter().filter(move |token| {
            &source[token.span.start as usize..token.span.end as usize] == name
        })
    };
    // Ordinary control keywords are colored lexically; the contextual
    // async and await keywords need semantic tokens.
    assert_eq!(
        role("async")
            .filter(|token| token.kind == SemanticKind::Keyword)
            .count(),
        1
    );
    assert_eq!(
        role("await")
            .filter(|token| token.kind == SemanticKind::Keyword)
            .count(),
        2
    );
    for (name, kind) in [
        ("item", SemanticKind::Variable),
        ("gate", SemanticKind::Parameter),
        ("token", SemanticKind::Parameter),
    ] {
        let declaration = role(name).find(|token| token.is_declaration).unwrap();
        assert_eq!(declaration.kind, kind);
        assert!(role(name).any(|token| token.definition == Some(declaration.span)));
    }
    let method = role("ReadAllAsync").next().unwrap();
    assert_eq!(method.kind, SemanticKind::Method);
    assert!(method.definition.is_none() && method.project_definition.is_none());
}

#[test]
fn async_branch_locals_resolve_to_their_own_scope() {
    let source = r#"using System.Threading.Tasks;
public sealed class Worker {
    public static async Task<i32> Select(Task<bool> condition, Task<i32> first, Task<i32> second) {
        if (await condition) {
            let item = await first;
            return item;
        } else {
            let item = await second;
            return item;
        }
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let item: Vec<_> = tokens
        .iter()
        .filter(|token| &source[token.span.start as usize..token.span.end as usize] == "item")
        .collect();
    assert_eq!(item.len(), 4);
    for pair in item.as_chunks::<2>().0 {
        assert_eq!(pair[0].kind, SemanticKind::Variable);
        assert!(pair[0].is_declaration);
        assert_eq!(pair[1].definition, Some(pair[0].span));
    }
    assert_ne!(item[0].span, item[2].span);
    assert_eq!(
        tokens
            .iter()
            .filter(|token| token.kind == SemanticKind::Keyword
                && &source[token.span.start as usize..token.span.end as usize] == "await")
            .count(),
        3
    );
}

#[test]
fn async_while_bindings_keep_scope_and_references() {
    let source = r#"using System.Threading.Tasks;
using System.Threading.Channels;
public sealed class Worker {
    public static async Task<i32> Run(ChannelReader<bool> flags, Task<i32> gate) {
        let mut sum = 0;
        while (await flags.ReadAsync()) {
            let item = await gate;
            if (item == 0) continue;
            sum += item;
        }
        let item = 1;
        return sum + item;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let role = |name| {
        tokens.iter().filter(move |token| {
            &source[token.span.start as usize..token.span.end as usize] == name
        })
    };
    let items = role("item").collect::<Vec<_>>();
    assert_eq!(items.len(), 5);
    assert!(items[0].is_declaration && items[3].is_declaration);
    assert_eq!(items[1].definition, Some(items[0].span));
    assert_eq!(items[2].definition, Some(items[0].span));
    assert_eq!(items[4].definition, Some(items[3].span));
    assert_eq!(
        role("await")
            .filter(|token| token.kind == SemanticKind::Keyword)
            .count(),
        2
    );
    let read = role("ReadAsync").next().unwrap();
    assert_eq!(read.kind, SemanticKind::Method);
}

#[test]
fn async_stepped_loop_bindings_keep_scope_and_references() {
    let source = r#"using System.Threading.Tasks;
using System.Threading.Channels;
public sealed class Worker {
    public static async Task<i32> Run(ChannelReader<i32> steps, ChannelReader<bool> flags) {
        let mut sum = 0;
        for (let mut i = 0; i < 10; i += await steps.ReadAsync()) {
            if (i == 0) continue;
            sum += i;
        }
        let i = 1;
        do {
            sum += i;
        } while (await flags.ReadAsync());
        return sum;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let role = |name| {
        tokens.iter().filter(move |token| {
            &source[token.span.start as usize..token.span.end as usize] == name
        })
    };
    let items = role("i").collect::<Vec<_>>();
    assert_eq!(items.len(), 7);
    assert!(items[0].is_declaration && items[5].is_declaration);
    for token in &items[1..5] {
        assert_eq!(token.definition, Some(items[0].span));
    }
    assert_eq!(items[6].definition, Some(items[5].span));
    assert_eq!(
        role("await")
            .filter(|token| token.kind == SemanticKind::Keyword)
            .count(),
        2
    );
}

#[test]
fn cancellable_channel_receive_overloads_have_checked_references() {
    let source = r#"using System.Threading;
using System.Threading.Tasks;
using System.Threading.Channels;
public sealed class Worker {
    public static async Task<i32> Run(ChannelReader<i32> reader, CancellationToken token) {
        let pending = reader.ReadAsync(token);
        if (await reader.WaitToReadAsync(token)) return await pending;
        return 0;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let role = |name| {
        tokens.iter().filter(move |token| {
            &source[token.span.start as usize..token.span.end as usize] == name
        })
    };
    for method in ["ReadAsync", "WaitToReadAsync"] {
        let token = role(method).next().unwrap();
        assert_eq!(token.kind, SemanticKind::Method);
    }
    let references: Vec<_> = role("token").collect();
    assert_eq!(references.len(), 3);
    assert!(references[0].is_declaration);
    assert!(
        references[1..]
            .iter()
            .all(|token| token.definition == Some(references[0].span))
    );
}

#[test]
fn cancellable_channel_writer_overload_has_checked_references() {
    let source = r#"using System.Threading;
using System.Threading.Tasks;
using System.Threading.Channels;
public sealed class Worker {
    public static async Task<i32> Run(ChannelWriter<i32> writer, CancellationToken token) {
        let pending = writer.WriteAsync(3, token);
        await pending;
        await writer.WriteAsync(4, token);
        return 7;
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Worker.ys", source, Env::default());
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    let role = |name| {
        tokens.iter().filter(move |token| {
            &source[token.span.start as usize..token.span.end as usize] == name
        })
    };
    let methods: Vec<_> = role("WriteAsync").collect();
    assert_eq!(methods.len(), 2);
    assert!(
        methods
            .iter()
            .all(|token| token.kind == SemanticKind::Method)
    );
    let references: Vec<_> = role("token").collect();
    assert_eq!(references.len(), 3);
    assert!(references[0].is_declaration);
    assert!(
        references[1..]
            .iter()
            .all(|token| token.definition == Some(references[0].span))
    );
}

#[test]
fn resolved_method_groups_keep_their_role_without_a_selected_runtime_overload() {
    // Shared.Same is the actual intrinsic call used by VLSI ResidentSessions.
    // The omitted declaring-type arguments leave no applicable overload for
    // navigation, but the library method group itself is resolved.
    let source = r#"public sealed class Probe {
        public bool One(Shared<i32> a, Shared<i32> b) => Shared.Same(a, b);
        public bool Two(Shared<i32> a, Shared<i32> b) => Shared<i32>.Same(a, b);
        public bool Three(Shared<i32>? a, Shared<i32>? b) => a != null && b != null && Shared.Same(a, b);
        public bool Missing(Shared<i32> a, Shared<i32> b) => Shared.NotARealMethod(a, b);
    }"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Probe.ys", source, Env::default());
    assert!(
        !diagnostics.is_empty(),
        "the deliberately missing method must be diagnosed"
    );
    for (at, _) in source.match_indices(".Same") {
        let start = at + 1;
        let token = tokens
            .iter()
            .find(|t| t.span.start as usize == start)
            .unwrap_or_else(|| panic!("missing method role at {start}"));
        assert_eq!(token.span.end as usize, start + "Same".len());
        assert_eq!(token.kind, SemanticKind::Method);
        assert!(
            !token.is_declaration
                && token.definition.is_none()
                && token.project_definition.is_none()
        );
    }
    let missing = source.find(".NotARealMethod").unwrap() + 1;
    assert!(!tokens.iter().any(|t| t.span.start as usize == missing));
}

#[test]
fn known_method_groups_stay_methods_without_guessing_an_overload() {
    let source = r#"public class Reader {
        public static i32 Read(i32 value) => value;
        public static string Read(string value) => value;
        public static i32 Bad() => Reader.Read();
        public static i32 Good() => Reader.Read(3);
        public static i32 Missing() => Reader.Unknown();
    }"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Reader.ys", source, Env::default());
    assert!(!diagnostics.is_empty());
    let at = |marker: &str| source.find(marker).unwrap() + "Reader.".len();
    let bad = tokens
        .iter()
        .find(|t| t.span.start as usize == at("Reader.Read()"))
        .unwrap();
    assert_eq!(bad.kind, SemanticKind::Method);
    assert!(bad.definition.is_none() && bad.project_definition.is_none());
    let good = tokens
        .iter()
        .find(|t| t.span.start as usize == at("Reader.Read(3)"))
        .unwrap();
    assert_eq!(good.kind, SemanticKind::Method);
    assert_eq!(
        good.definition.unwrap().start as usize,
        source.find("Read(i32").unwrap()
    );
    assert!(
        !tokens
            .iter()
            .any(|t| t.span.start as usize == at("Reader.Unknown()"))
    );
}

#[test]
fn public_api_and_delegate_methods_have_resolved_semantic_roles() {
    let source = r#"using Yog;
public delegate i32 Reader(i32 value);
public class Probe {
    public void Read(Reader handler) {
        Chat.Broadcast("test");
        Player.Online();
        handler.Invoke(3);
        handler(4);
        Chat.MissingMethod();
    }
}"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Probe.ys", source, Env::default());
    assert!(
        !diagnostics.is_empty(),
        "the deliberately missing method must fail"
    );
    for name in ["Broadcast", "Online", "Invoke"] {
        let marker = format!(".{name}(");
        let at = source.find(&marker).unwrap() + 1;
        let token = tokens
            .iter()
            .find(|t| t.span.start as usize == at)
            .unwrap_or_else(|| panic!("missing method role for {name}"));
        assert_eq!(token.kind, SemanticKind::Method);
        assert!(token.definition.is_none() && token.project_definition.is_none());
    }
    let missing = source.find(".MissingMethod").unwrap() + 1;
    assert!(!tokens.iter().any(|t| t.span.start as usize == missing));
    let local = source.find("handler(4)").unwrap();
    let token = tokens
        .iter()
        .find(|t| t.span.start as usize == local)
        .unwrap();
    assert_eq!(token.kind, SemanticKind::Parameter);
}

#[test]
fn delegate_method_groups_keep_method_color_even_with_an_incompatible_shape() {
    let source = r#"public class Reader {
        public static i32 Read(i32 value) => value;
        public i32 Times(i32 value) => value;
        public Func<i32, i32> Callback { get; set; }
        public void Use(Reader reader, Func<i32, i32> local) {
            Func<i32, i32> good = Reader.Read;
            Func<string, i32> malformedStatic = Reader.Read;
            Func<string, i32> malformedInstance = reader.Times;
            Func<i32, i32> property = reader.Callback;
            Func<i32, i32> copy = local;
            Func<i32, i32> missing = reader.Missing;
        }
    }"#;
    let (diagnostics, tokens) =
        yog_script_analyze::check_with_semantics("Reader.ys", source, Env::default());
    assert!(!diagnostics.is_empty());
    let at = |marker: &str, name: &str| {
        let start = source.find(marker).unwrap() + marker.find(name).unwrap();
        tokens.iter().find(|t| t.span.start as usize == start)
    };
    // Name starts after the owner (which itself begins with Read).
    let good = tokens
        .iter()
        .find(|t| {
            t.span.start as usize
                == source.find("good = Reader.Read").unwrap() + "good = Reader.".len()
        })
        .unwrap();
    assert_eq!(good.kind, SemanticKind::Method);
    assert!(good.definition.is_some());
    for (marker, prefix) in [
        ("malformedStatic = Reader.Read", "malformedStatic = Reader."),
        (
            "malformedInstance = reader.Times",
            "malformedInstance = reader.",
        ),
    ] {
        let start = source.find(marker).unwrap() + prefix.len();
        let token = tokens
            .iter()
            .find(|t| t.span.start as usize == start)
            .expect("known method group should keep its semantic category");
        assert_eq!(token.kind, SemanticKind::Method);
        assert!(token.definition.is_none() && token.project_definition.is_none());
    }
    assert_eq!(
        at("reader.Callback", "Callback").unwrap().kind,
        SemanticKind::Property
    );
    assert_eq!(
        at("copy = local", "local").unwrap().kind,
        SemanticKind::Parameter
    );
    assert!(at("reader.Missing", "Missing").is_none());
}

#[test]
fn known_bare_method_members_keep_their_role_while_typing_a_call() {
    let source = r#"using Yog;
    using System.Collections;
    public class Reader {
        public static i32 Read(i32 value) => value;
        public static string Read(string value) => value;
        public i32 Times(i32 value) => value;
        public i32 Value { get; set; }
        public void Use(Reader reader, List<i32> values) {
            let one = Reader.Read;
            let two = reader.Times;
            let api = Chat.Broadcast;
            let collection = values.Add;
            let property = reader.Value;
            let missing = reader.Missing;
        }
    }"#;
    let (_, tokens) = yog_script_analyze::check_with_semantics("Reader.ys", source, Env::default());
    let member = |marker: &str| {
        let start = source.find(marker).unwrap() + marker.find('.').unwrap() + 1;
        tokens.iter().find(|t| t.span.start as usize == start)
    };
    for name in [
        "Reader.Read;",
        "reader.Times;",
        "Chat.Broadcast;",
        "values.Add;",
    ] {
        let token = member(name).expect("known method while typing the call");
        assert_eq!(token.kind, SemanticKind::Method);
        // No overload or call has been selected yet.
        assert!(token.definition.is_none() && token.project_definition.is_none());
    }
    assert_eq!(
        member("reader.Value;").unwrap().kind,
        SemanticKind::Property
    );
    assert!(member("reader.Missing;").is_none());
}

#[test]
fn indexed_game_method_members_keep_their_role_before_call_parentheses() {
    use yog_script_analyze::index::{Class, ClassIndex, Member, Side, access};
    let method = |name: &str, desc: &str, access| Member {
        name: name.into(),
        desc: desc.into(),
        access,
    };
    let game = ClassIndex {
        mc: "1.21.1".into(),
        classes: vec![Class {
            name: "net/minecraft/world/entity/player/Player".into(),
            side: Side::Shared,
            access: access::PUBLIC,
            extends: None,
            implements: vec![],
            fields: vec![],
            methods: vec![
                method("getHealth", "()F", access::PUBLIC),
                method("setHealth", "(F)V", access::PUBLIC),
                method("secretAction", "(I)V", access::PRIVATE),
            ],
        }],
    };
    let source = r#"targets mc 1.21.1..1.21.1;
using Player = System.Game.World.Entity.Player.Player;
void Probe(Player player) {
    let pending = player.SetHealth;
    player.SetHealth(2.0f32);
    let health = player.Health;
    let missing = player.Missing;
    let secret = player.SecretAction;
}"#;
    let (_, tokens) = yog_script_analyze::check_with_semantics(
        "Probe.yns",
        source,
        Env {
            game: Some(&game),
            ..Env::default()
        },
    );
    let member = |needle: &str| {
        let start = source.find(needle).unwrap() + needle.find('.').unwrap() + 1;
        tokens.iter().find(|t| t.span.start as usize == start)
    };
    for name in ["player.SetHealth;", "player.SetHealth("] {
        let token = member(name).expect("known indexed game method should be highlighted");
        assert_eq!(token.kind, SemanticKind::Method);
        // External game methods have no authored definition in this file.
        assert!(token.definition.is_none() && token.project_definition.is_none());
    }
    assert!(member("player.Health;").is_none_or(|t| t.kind != SemanticKind::Method));
    assert!(member("player.Missing;").is_none());
    assert!(member("player.SecretAction;").is_none());
}

#[test]
fn bound_generic_methods_keep_their_role_before_call_parentheses() {
    let source = r#"public interface Reader {
        public i32 Read(i32 value);
        public i32 Count { get; }
    }
    public class Probe {
        public void Use<T>(T reader) where T : Reader {
            let pending = reader.Read;
            let resolved = reader.Read(3);
            let count = reader.Count;
            let missing = reader.Missing;
        }
    }"#;
    let (_, tokens) = yog_script_analyze::check_with_semantics("Probe.ys", source, Env::default());
    let member = |needle: &str| {
        let start = source.find(needle).unwrap() + needle.find('.').unwrap() + 1;
        tokens.iter().find(|t| t.span.start as usize == start)
    };
    let pending = member("reader.Read;").expect("known method on a checked generic constraint");
    assert_eq!(pending.kind, SemanticKind::Method);
    assert!(pending.definition.is_none() && pending.project_definition.is_none());
    assert_eq!(member("reader.Read(").unwrap().kind, SemanticKind::Method);
    assert!(member("reader.Count;").is_none_or(|t| t.kind != SemanticKind::Method));
    assert!(member("reader.Missing;").is_none());
}

#[test]
fn generated_resource_nested_type_and_property_navigate_across_files() {
    let source = "public static class Res { public static class Strings { public static string Title => \"a.b\"; } }";
    let other = declarations("Resources.g.ys", source, Env::default());
    let usage = "string Run() => Res.Strings.Title;";
    let env = Env {
        others: &[&other],
        ..Env::default()
    };
    let tokens = semantic_tokens("Usage.ys", usage, env);
    for (name, kind) in [
        ("Strings", SemanticKind::Type),
        ("Title", SemanticKind::Property),
    ] {
        let start = usage.find(name).unwrap();
        let token = tokens
            .iter()
            .find(|t| t.span.start as usize == start)
            .unwrap();
        assert_eq!(token.kind, kind);
        let definition = token
            .project_definition
            .as_ref()
            .expect("project definition");
        assert_eq!(definition.source, 0);
        assert_eq!(
            &source[definition.span.start as usize..definition.span.end as usize],
            name
        );
    }
}
