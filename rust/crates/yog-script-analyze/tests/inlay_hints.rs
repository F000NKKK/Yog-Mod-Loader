use yog_script_analyze::{Env, declarations, inferred_type_hints};

fn hints<'a>(source: &'a str, env: Env<'_>) -> Vec<(&'a str, String)> {
    inferred_type_hints("Editor.ys", source, env)
        .into_iter()
        .map(|hint| {
            (
                &source[hint.span.start as usize..hint.span.end as usize],
                hint.ty,
            )
        })
        .collect()
}

#[test]
fn inferred_locals_and_tuple_bindings_use_actual_types() {
    let source = "i32 Demo() { i32 typed = 1; let inferred = typed + 2; let (flag, count) = (true, 4); return inferred; }";
    assert_eq!(
        hints(source, Env::default()),
        vec![
            ("inferred", "i32".into()),
            ("flag", "bool".into()),
            ("count", "i32".into())
        ]
    );
}

#[test]
fn inlay_types_follow_project_declarations_not_spelling() {
    let sibling = declarations(
        "Library.ys",
        "class Reader { public static string Read() => \"ok\"; }",
        Env::default(),
    );
    let source = "string Demo() { let result = Reader.Read(); return result; }";
    let others = [sibling.as_slice()];
    assert_eq!(
        hints(
            source,
            Env {
                others: &others,
                ..Env::default()
            }
        ),
        vec![("result", "string".into())]
    );
}

#[test]
fn unresolved_bindings_do_not_guess_a_type() {
    let source = "void Demo() { let unknown = Missing(); }";
    assert!(hints(source, Env::default()).is_empty());
}

fn parameter_hints(source: &str) -> Vec<(&str, String)> {
    yog_script_analyze::inlay_hints("Editor.ys", source, Env::default())
        .parameters
        .into_iter()
        .map(|hint| {
            (
                &source[hint.span.start as usize..hint.span.end as usize],
                hint.name,
            )
        })
        .collect()
}

#[test]
fn parameter_names_follow_selected_overload_and_skip_redundant_names() {
    let source = r#"i32 Read(i32 count) => count;
string Read(string path) => path;
void Demo() {
    i32 count = 4;
    Read(count);
    Read(6);
    Read("file");
    Read(true);
    Missing(3);
}"#;
    assert_eq!(
        parameter_hints(source),
        vec![("6", "count".into()), ("\"file\"", "path".into())]
    );
}

#[test]
fn constructor_parameter_names_follow_actual_arguments() {
    let source = r#"class Box<T>(T value, i32 count) {}
Box<string> Make() => new Box<string>("item", 3);"#;
    assert_eq!(
        parameter_hints(source),
        vec![("\"item\"", "value".into()), ("3", "count".into())]
    );
}

#[test]
fn parameter_hints_follow_unsaved_sibling_declarations() {
    let source = "i32 Use() => Reader.Read(3, 4);";
    let sibling = declarations(
        "Library.ys",
        "class Reader { public static i32 Read(i32 start, i32 count) => count; }",
        Env::default(),
    );
    let hints = yog_script_analyze::inlay_hints(
        "Editor.ys",
        source,
        Env {
            others: &[&sibling],
            ..Env::default()
        },
    );
    assert_eq!(
        hints
            .parameters
            .iter()
            .map(|h| h.name.as_str())
            .collect::<Vec<_>>(),
        vec!["start", "count"]
    );
}

#[test]
fn variadic_parameter_hints_label_only_the_first_expanded_argument() {
    let source = r#"i32 Count(string title, params i32[] values) => values.Length;
i32 Use() => Count("x", 1, 2, 3);"#;
    assert_eq!(
        parameter_hints(source),
        vec![("\"x\"", "title".into()), ("1", "values".into())]
    );
}
