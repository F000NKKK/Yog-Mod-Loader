//! The game's classes as Yog Script sees them: JVM descriptors as types,
//! and members by C#'s names — a getter is a property (`Health` is
//! `getHealth()`, `isDay()` is `IsDay`, `level()` is `Level`), a method
//! PascalCase (`Hurt` is `hurt`), a field PascalCase (`FoodData` is `foodData`).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::model::Type;
use crate::index::{Class, Lookup, Member, access};
use crate::{CompletionName, SemanticKind};

/// The JVM's string class: Yog Script's `string`.
use yog_script_ids::jvm::STRING_INTERNAL as JAVA_STRING;
/// What a getter's name starts with.
const GETTER_PREFIXES: [&str; 2] = ["get", "is"];

/// The type a field descriptor (`I`, `Ljava/lang/String;`, `[F`) names, and
/// the rest of the descriptor after it.
pub(crate) fn parse_desc(desc: &str) -> Option<(Type, &str)> {
    let mut chars = desc.chars();
    let ty = match chars.next()? {
        'I' => Type::I32,
        'S' => Type::I16,
        'J' => Type::I64,
        'F' => Type::F32,
        'D' => Type::F64,
        'Z' => Type::Bool,
        'B' => Type::I8,
        'C' => Type::Char,
        'V' => Type::Void,
        '[' => {
            let (item, rest) = parse_desc(chars.as_str())?;
            if item == Type::Void {
                return None;
            }
            return Some((Type::Array(Box::new(item), 1), rest));
        }
        'L' => {
            let rest = chars.as_str();
            let end = rest.find(';')?;
            let name = &rest[..end];
            if name.is_empty() {
                return None;
            }
            let ty = if name == JAVA_STRING {
                Type::String
            } else {
                Type::Game(name.to_string())
            };
            return Some((ty, &rest[end + 1..]));
        }
        _ => return None,
    };
    Some((ty, chars.as_str()))
}

/// A method descriptor `(params)ret` as its parameters' and result's types.
pub(crate) fn method_types(desc: &str) -> Option<(Vec<Type>, Type)> {
    let mut rest = desc.strip_prefix('(')?;
    let mut params = Vec::new();
    while !rest.starts_with(')') {
        let (ty, after) = parse_desc(rest)?;
        if ty == Type::Void {
            return None;
        }
        params.push(ty);
        rest = after;
    }
    let (ret, trailing) = parse_desc(&rest[1..])?;
    trailing.is_empty().then_some((params, ret))
}

/// `Health` → `health`.
fn camel(name: &str) -> String {
    yog_codegen::camel(name)
}

fn is_public(m: &Member) -> bool {
    m.access & access::PUBLIC != 0
}

/// What a C# member name reaches on a game class.
pub(crate) enum Found {
    /// A field or a getter: the value's type.
    Value(Type),
    /// Methods of that name: each one's parameters and result.
    Methods(Vec<(Vec<Type>, Type)>),
    Nothing,
    /// A member it can't use as written (not public, not readable): not checked.
    Unsure,
}

/// The member `name` (as a source writes it) of `class`: a getter or a
/// field when `call` is false, the methods when it's called.
pub(crate) fn member<'i>(lookup: &Lookup<'i>, class: &'i Class, name: &str, call: bool) -> Found {
    let java = camel(name);
    if call {
        let methods: Vec<_> = lookup
            .methods(class, &java)
            .into_iter()
            .filter(|m| is_public(m))
            .filter_map(|m| method_types(&m.desc))
            .collect();
        return if methods.is_empty() {
            Found::Nothing
        } else {
            Found::Methods(methods)
        };
    }
    if let Some((_, ret)) = readable_getter(lookup, class, name) {
        return Found::Value(ret);
    }
    match lookup.field(class, &java) {
        Some(f) if is_public(f) => {
            parse_desc(&f.desc).map_or(Found::Unsure, |(t, _)| Found::Value(t))
        }
        Some(_) => Found::Unsure,
        None => Found::Nothing,
    }
}

/// Preserve the same precedence as value resolution, including a getter
/// that shadows a field or an inherited spelling.
fn readable_getter<'i>(
    lookup: &Lookup<'i>,
    class: &'i Class,
    name: &str,
) -> Option<(&'i Member, Type)> {
    let getters = GETTER_PREFIXES
        .iter()
        .map(|p| format!("{p}{name}"))
        .chain([camel(name)]);
    for getter in getters {
        if let Some(result) = lookup
            .methods(class, &getter)
            .into_iter()
            .filter(|m| is_public(m))
            .filter_map(|m| method_types(&m.desc).map(|(params, ret)| (m, params, ret)))
            .find(|(_, params, ret)| params.is_empty() && *ret != Type::Void)
        {
            return Some((result.0, result.2));
        }
    }
    None
}

/// Complete only names that the indexed instance resolver can reach.
/// Metadata has no source declaration or parameter names, so keep one honest
/// name per spelling rather than inventing signatures or snippets.
pub(crate) fn complete_members<'i>(lookup: &Lookup<'i>, class: &'i Class) -> Vec<CompletionName> {
    let mut methods = BTreeSet::new();
    let mut properties = BTreeSet::new();
    let mut seen = HashSet::new();
    let mut pending = vec![class];
    while let Some(current) = pending.pop() {
        if !seen.insert(current.name.as_str()) {
            continue;
        }
        for member in &current.methods {
            let java = member.name.as_str();
            methods.insert(java);
            if member.desc.starts_with("()") {
                let name = java
                    .strip_prefix("get")
                    .filter(|suffix| suffix.chars().next().is_some_and(char::is_uppercase))
                    .map_or_else(|| yog_codegen::pascal(java), str::to_owned);
                properties.insert(name);
            }
        }
        properties.extend(
            current
                .fields
                .iter()
                .map(|member| yog_codegen::pascal(&member.name)),
        );
        pending.extend(
            current
                .extends
                .iter()
                .chain(&current.implements)
                .filter_map(|name| lookup.class(name)),
        );
    }
    let mut choices = BTreeMap::new();
    for java in methods {
        let spelling = yog_codegen::pascal(java);
        if camel(&spelling) == java
            && legal_spelling(&spelling)
            && lookup
                .methods(class, java)
                .into_iter()
                .any(completable_instance_method)
        {
            choices.insert(spelling, SemanticKind::Method);
        }
    }
    for spelling in properties {
        if legal_spelling(&spelling) && completable_property(lookup, class, &spelling) {
            // A bare read is a property even when the same spelling can also
            // be called. Calling it is still supported; don't offer duplicates.
            choices.insert(spelling, SemanticKind::Property);
        }
    }
    choices
        .into_iter()
        .map(|(name, kind)| CompletionName::new(name, kind))
        .collect()
}

fn legal_spelling(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(crate::lexer::is_ident_start) && chars.all(crate::lexer::is_ident_char)
}

/// Check the actual selected member, not merely an accessible ancestor with
/// the same name. The indexed lookup can resolve static or synthetic values
/// in other contexts; this explicit instance editor surface must not offer them.
fn completable_property<'i>(lookup: &Lookup<'i>, class: &'i Class, name: &str) -> bool {
    if let Some((getter, _)) = readable_getter(lookup, class, name) {
        return completable_instance_method(getter)
            && getter
                .desc
                .strip_prefix("()")
                .is_some_and(valid_value_descriptor);
    }
    lookup.field(class, &camel(name)).is_some_and(|field| {
        is_public(field)
            && field.access & (access::STATIC | access::SYNTHETIC) == 0
            && valid_value_descriptor(&field.desc)
    })
}

fn valid_value_descriptor(desc: &str) -> bool {
    // No void, trailing bytes, or malformed array/object descriptor.
    parse_desc(desc).is_some_and(|(ty, rest)| ty != Type::Void && rest.is_empty())
}

fn completable_instance_method(member: &Member) -> bool {
    is_public(member)
        && member.access & (access::STATIC | access::SYNTHETIC) == 0
        && method_types(&member.desc).is_some()
}

#[cfg(test)]
mod tests;
