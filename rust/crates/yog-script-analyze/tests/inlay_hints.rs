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
