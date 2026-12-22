//! Type navigation comes from the checker's selected nominal declaration.
use super::{SymbolSource, written_name};
use crate::token::Span;
use crate::{Env, check_source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDefinition {
    /// None is the current buffer; Some indexes Env::others.
    pub source: Option<usize>,
    pub span: Span,
    pub spelling: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeDefinitionMark {
    pub span: Span,
    pub spelling: String,
    pub target: Span,
    pub target_name: String,
    pub origin: SymbolSource,
}

/// Jump to a written, unambiguous nominal type selected by type checking
/// rather than matching the name of the value with a type's spelling.
#[must_use]
pub fn type_definition(
    name: &str,
    text: &str,
    offset: usize,
    env: Env<'_>,
) -> Option<TypeDefinition> {
    let checked = check_source(name, text, env, true);
    let mut selected = None;
    for mark in checked.types.type_definitions() {
        if !(mark.span.start as usize..mark.span.end as usize).contains(&offset)
            || !written_name(text, mark.span, &mark.spelling)
        {
            continue;
        }
        let source = match mark.origin {
            SymbolSource::Current => {
                if !written_name(text, mark.target, &mark.target_name) {
                    continue;
                }
                None
            }
            SymbolSource::Other(index) => Some(index),
        };
        let target = TypeDefinition {
            source,
            span: mark.target,
            spelling: mark.target_name.clone(),
        };
        if selected
            .as_ref()
            .is_some_and(|previous| previous != &target)
        {
            return None;
        }
        selected = Some(target);
    }
    selected
}

/// Concrete authored nominal descendants and method implementation slots.
/// Method declarations use checked signatures, while a call requires an
/// applicable overload and a proven receiver type. Unresolved contracts and
/// substitutions are omitted rather than guessed.
#[must_use]
pub fn type_implementations(
    name: &str,
    text: &str,
    offset: usize,
    env: Env<'_>,
) -> Vec<TypeDefinition> {
    let checked = crate::check_source_for(name, text, env, true, Some(offset));
    checked
        .types
        .implementations
        .into_iter()
        .filter(|target| {
            target.source.is_some() || written_name(text, target.span, &target.spelling)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implementations_follow_checked_bases_and_exact_arity() {
        let text = concat!(
            "interface NavigationProbe {}\n",
            "interface NavigationProbe<T> {}\n",
            "abstract class Middle : NavigationProbe {}\n",
            "class Direct : NavigationProbe {}\n",
            "class Leaf : Middle {}\n",
            "class Generic : NavigationProbe<i32> {}\n",
            "class Unrelated {}\n",
            "void Use(NavigationProbe value) {}"
        );
        let find = |cursor: usize| {
            type_implementations("probe.ys", text, cursor, Env::default())
                .into_iter()
                .map(|target| target.spelling)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            find(text.find("NavigationProbe").unwrap()),
            ["Direct", "Leaf"]
        );
        assert_eq!(find(text.find("NavigationProbe<T>").unwrap()), ["Generic"]);
        assert_eq!(
            find(text.rfind("NavigationProbe value").unwrap()),
            ["Direct", "Leaf"]
        );
        assert!(find(text.find("NavigationProbe<i32>").unwrap()).is_empty());
        assert!(find(text.find("Unrelated").unwrap()).is_empty());
    }

    #[test]
    fn inferred_and_explicit_locals_navigate_to_the_checked_type() {
        let text = "class Reader {}\nclass Writer {}\nvoid Use() { let reader = new Reader(); Writer writer = new Writer(); let a = reader; let b = writer; }";
        for (usage, expected) in [("reader;", "Reader"), ("writer;", "Writer")] {
            let at = text.rfind(usage).unwrap();
            let found = type_definition("probe.ys", text, at, Env::default()).unwrap();
            assert_eq!(found.source, None);
            assert_eq!(found.spelling, expected);
            assert_eq!(found.span.start as usize, text.find(expected).unwrap());
        }
    }

    #[test]
    fn exact_generic_arity_and_written_parameter_types() {
        let text = concat!(
            "class NavigationProbe<T> {}\nclass NavigationProbe<T,U> {}\n",
            "void Use(NavigationProbe<i32> one, NavigationProbe<i32,i32> two) { let a = one; let b = two; }"
        );
        let one = text.find("NavigationProbe<T>").unwrap();
        let two = text.find("NavigationProbe<T,U>").unwrap();
        for (cursor, expected) in [
            (text.find("NavigationProbe<i32>").unwrap(), one),
            (text.find("one,").unwrap(), one),
            (text.rfind("one;").unwrap(), one),
            (text.find("NavigationProbe<i32,i32>").unwrap(), two),
            (text.find("two)").unwrap(), two),
            (text.rfind("two;").unwrap(), two),
        ] {
            let target = type_definition("probe.ys", text, cursor, Env::default())
                .unwrap_or_else(|| {
                    let checked = check_source("probe.ys", text, Env::default(), true);
                    panic!(
                        "missing target at {cursor} expecting offset {expected}; marks: {:?}; diagnostics: {:?}",
                        checked.types.type_definitions(), checked.problems
                    )
                });
            assert_eq!(target.span.start as usize, expected);
        }
        let primitive = text.find("i32").unwrap();
        assert!(type_definition("probe.ys", text, primitive, Env::default()).is_none());
    }
    fn implementation_offsets(source: &str, at: &str) -> Vec<usize> {
        let parsed = crate::parse("probe.ys", source);
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
        type_implementations("probe.ys", source, source.find(at).unwrap(), Env::default())
            .into_iter()
            .map(|target| target.span.start as usize)
            .collect()
    }

    #[test]
    fn implementations_match_exact_overloads_and_closed_interface_calls() {
        let source = concat!(
            "interface NavigationContract<T> { T Read(T value); }\n",
            "class NavigationNumber : NavigationContract<i32> { public i32 Read(i32 value) => value; public i32 Read(string value) => 0; }\n",
            "class NavigationGeneric<X> : NavigationContract<X> { public X Read(X value) => value; }\n",
            "class NavigationExplicit : NavigationContract<string> { string NavigationContract<string>.Read(string value) => value; }\n",
            "class NavigationUnrelated { public i32 Read(i32 value) => value; }\n",
            "i32 Use(NavigationContract<i32> target) => target.Read(7);\n"
        );
        let one = source.find("Read(i32 value) => value").unwrap();
        assert_eq!(
            implementation_offsets(source, "Read(T value)"),
            [
                one,
                source.find("Read(X value)").unwrap(),
                source.find("Read(string value) => value").unwrap()
            ]
        );
        assert_eq!(implementation_offsets(source, "Read(7)"), [one]);
    }

    #[test]
    fn implementations_respect_new_virtual_slots_and_overloads() {
        let source = concat!(
            "class NavigationBase { public virtual i32 Read(i32 value) => 0; public virtual i32 Read(string value) => 1; }\n",
            "class NavigationMiddle : NavigationBase { public override i32 Read(i32 value) => 2; public override i32 Read(string value) => 3; }\n",
            "class NavigationLeaf : NavigationMiddle { public override i32 Read(i32 value) => 4; }\n",
            "class NavigationHidden : NavigationBase { public virtual new i32 Read(i32 value) => 5; }\n",
            "class NavigationOther : NavigationHidden { public override i32 Read(i32 value) => 6; }\n",
            "i32 Use(NavigationBase target) => target.Read(7);\n",
            "i32 Invalid(NavigationBase target) => target.Read(true);\n"
        );
        let expected = [
            source.find("Read(i32 value) => 2").unwrap(),
            source.find("Read(i32 value) => 4").unwrap(),
        ];
        assert_eq!(
            implementation_offsets(source, "Read(i32 value) => 0"),
            expected
        );
        assert_eq!(implementation_offsets(source, "Read(7)"), expected);
        assert_eq!(
            implementation_offsets(source, "Read(string value) => 1"),
            [source.find("Read(string value) => 3").unwrap()]
        );
        assert!(implementation_offsets(source, "Read(true)").is_empty());
    }

    #[test]
    fn implementations_follow_inherited_public_interface_slot_not_hidden_members() {
        let source = concat!(
            "interface NavigationReader { i32 Read(); }\n",
            "class NavigationBase { public virtual i32 Read() => 1; }\n",
            "class NavigationIntroducer : NavigationBase, NavigationReader {}\n",
            "class NavigationOverride : NavigationIntroducer { public override i32 Read() => 2; }\n",
            "class NavigationHidden : NavigationIntroducer { public virtual new i32 Read() => 3; }\n",
            "class NavigationElsewhere : NavigationBase { public override i32 Read() => 4; }\n"
        );
        assert_eq!(
            implementation_offsets(source, "Read();"),
            [
                source.find("Read() => 1").unwrap(),
                source.find("Read() => 2").unwrap()
            ]
        );
    }

    #[test]
    fn implementations_select_closed_sibling_by_origin_not_same_spelling() {
        let base = "interface NavigationReader { i32 Read(i32 value); }";
        let sibling = "class NavigationCounter : NavigationReader { public i32 Read(i32 value) => value; public i32 Read(string value) => 0; }";
        let other = crate::declarations("Closed.ys", sibling, Env::default());
        let target = type_implementations(
            "Open.ys",
            base,
            base.find("Read(i32").unwrap(),
            Env {
                others: &[&other],
                ..Env::default()
            },
        );
        assert_eq!(target.len(), 1);
        assert_eq!(target[0].source, Some(0));
        assert_eq!(
            target[0].span.start as usize,
            sibling.find("Read(i32").unwrap()
        );
    }
}
