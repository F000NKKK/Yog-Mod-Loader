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
