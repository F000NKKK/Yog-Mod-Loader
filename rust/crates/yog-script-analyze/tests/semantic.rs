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
fn jumps_only_to_lexically_resolved_bindings() {
    let source = "// 🧪 тест\ni32 Other(i32 value) => value;\ni32 Same(i32 value) => value;\ni32 Add(i32 v) => v;\ni32 Add(i32 a, i32 b) => a + b;\ni32 Call() => Add(1, 2);";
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
    let use_at = source.find("Add(1, 2)").expect("overloaded call");
    assert_eq!(token_at(use_at).definition, None);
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
    assert!(token("Add(1, 2)").definition.is_none());
}
