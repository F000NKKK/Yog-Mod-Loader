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
