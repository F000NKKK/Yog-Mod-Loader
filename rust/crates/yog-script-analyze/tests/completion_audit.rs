use yog_script_analyze::{Env, complete_expressions, complete_members_in};

#[test]
fn completes_members_types_and_namespaces_at_authored_sites() {
    for (expected, marked) in [
        (
            "Label",
            "class PortViewModel { public string Label = \"\"; public void Load() { Lab|; } }",
        ),
        (
            "_mode",
            "class PortViewModel { private i32 _mode = 0; public void Load() { _mo|; } }",
        ),
        (
            "SelectInput",
            "class PortViewModel { public void SelectInput() {} public void Load() { Sel|; } }",
        ),
        (
            "PortViewModel",
            "class PortViewModel {} class Port { public void Open() { let vm = new PortV|(); } }",
        ),
        (
            "PortViewModel",
            "class PortViewModel {} class Port { public void Open() { let vm = new PortV| } }",
        ),
        (
            "Entry",
            "class Entry {} class Port { public List<Ent|> Values; }",
        ),
        (
            "Models",
            "namespace App.Models { public class PortViewModel {} } class Port { public App.Mod| ViewModel; }",
        ),
        ("Collections", "using System.Col|; class Port {}"),
        (
            "Label",
            "class PortViewModel { public string Label = \"\"; public void Load() { this.La|; } }",
        ),
        (
            "Open",
            "class PortViewModel { public static void Open() {} public void Load() { PortViewModel.Op|; } }",
        ),
    ] {
        let at = marked.find('|').unwrap();
        let text = marked.replace('|', "");
        let result = complete_members_in("Port.ys", &text, at, Env::default())
            .or_else(|| complete_expressions("Port.ys", &text, at, Env::default()));
        assert!(
            result.is_some_and(|r| r.names.iter().any(|n| n.spelling == expected)),
            "{marked}: {expected}"
        );
    }
}

fn complete(marked: &str) -> Option<yog_script_analyze::Completion> {
    let at = marked.find('|').unwrap();
    let source = marked.replace('|', "");
    complete_members_in("Port.ys", &source, at, Env::default())
        .or_else(|| complete_expressions("Port.ys", &source, at, Env::default()))
}

#[test]
fn respects_static_scope_shadowing_and_case_insensitive_prefix() {
    use yog_script_analyze::SemanticKind;
    let result = complete(
        "class Port { public i32 Label; public static i32 Limit; static void Open() { l|; } }",
    )
    .unwrap();
    assert!(result.names.iter().any(|n| n.spelling == "Limit"));
    assert!(!result.names.iter().any(|n| n.spelling == "Label"));
    let result =
        complete("class Port { public i32 Label; void Open() { let Label = 2; lab|; } }").unwrap();
    let labels: Vec<_> = result
        .names
        .iter()
        .filter(|n| n.spelling == "Label")
        .collect();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].kind, SemanticKind::Variable);
}

#[test]
fn does_not_offer_candidates_in_non_code() {
    for marked in [
        "class Port { i32 Label; void Open() { /* lab| */ } }",
        "class Port { string Label; void Open() { let s = \"lab|\"; } }",
        "class Port { i32 Label; void Open() { let lab| = 1; } }",
    ] {
        assert!(complete(marked).is_none(), "{marked}");
    }
}

#[test]
fn types_from_real_project_sources_and_generic_parameters_keep_their_scope() {
    use yog_script_analyze::SemanticKind;
    let models = yog_script_analyze::declarations(
        "Models.ys",
        "namespace App.Models; public class Row<T> {}",
        Env::default(),
    );
    let others = [models.as_slice()];
    let env = Env {
        others: &others,
        ..Env::default()
    };
    let source = "using App.Models; class Port { public Ro Value; }";
    let at = source.find("Ro ").unwrap() + 2;
    let result = complete_expressions("Port.ys", source, at, env).unwrap();
    let row = result
        .names
        .iter()
        .find(|candidate| candidate.spelling == "Row")
        .unwrap();
    assert_eq!(row.label_suffix.as_deref(), Some("<T>"));
    let source = "class Port { public Ro Value; }";
    let at = source.find("Ro ").unwrap() + 2;
    let result = complete_expressions("Port.ys", source, at, env).unwrap();
    assert!(
        !result
            .names
            .iter()
            .any(|candidate| candidate.spelling == "Row")
    );
    let result = complete("class Port<TValue> { public List<TVa|> Values; }").unwrap();
    assert!(
        result
            .names
            .iter()
            .any(|candidate| candidate.spelling == "TValue"
                && candidate.kind == SemanticKind::TypeParameter)
    );
}
