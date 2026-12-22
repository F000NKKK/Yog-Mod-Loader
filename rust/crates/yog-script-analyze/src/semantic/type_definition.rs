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

/// Concrete authored descendants of a nominal declaration, or a reference
/// to a non-generic nominal type. Closed generic references and method
/// overrides require substitution-aware member matching and are not guessed.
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
}
