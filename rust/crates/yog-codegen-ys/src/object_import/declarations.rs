//! Reconstruct source declarations from checked dependency templates, never
//! from closed wire slots. Only a separate, verified binding can dispatch.

use std::{collections::BTreeMap, fmt::Write as _};

use yog_codegen::Identifiers;
use yog_event::bus::{
    ObjectInterfaceTemplate, ObjectMember, ObjectMemberKind, ObjectMethodDeclaration,
    ObjectTypeParameter, ObjectVariance,
};
use yog_script_analyze::{ast, parse, spelling, words};

use crate::Ys;
use crate::interop::GeneratedFile;

type Result<T> = std::result::Result<T, String>;

fn name(value: &str) -> Result<String> {
    if spelling::is_identifier(value) {
        Ok(Ys::ident(value))
    } else {
        Err("invalid name in imported interface declaration".into())
    }
}

/// Canonical types contain only identifiers, generic/tuple/array delimiters,
/// and positional variables. Reject source tokens outside that alphabet before
/// handing the resulting declaration to the actual Yog Script reader.
pub(super) fn ty(value: &str, scope: &[String]) -> Result<String> {
    let mut result = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            if result
                .chars()
                .last()
                .is_some_and(|c| !matches!(c, '<' | '(' | ','))
            {
                return Err("invalid template variable boundary".into());
            }
            let digits: String =
                std::iter::from_fn(|| chars.next_if(|next| next.is_ascii_digit())).collect();
            let index = digits
                .parse::<usize>()
                .map_err(|_| "invalid template variable")?;
            result.push_str(scope.get(index).ok_or("unbound template variable")?);
        } else if c.is_alphanumeric()
            || matches!(
                c,
                '_' | '@' | '.' | '<' | '>' | ',' | '?' | '[' | ']' | '(' | ')'
            )
        {
            result.push(c);
        } else {
            return Err("invalid canonical type in imported interface declaration".into());
        }
    }
    if result.is_empty() {
        return Err("empty imported interface type".into());
    }
    Ok(result)
}

fn generic_names(generics: &[ObjectTypeParameter]) -> Result<Vec<String>> {
    generics.iter().map(|g| name(&g.name)).collect()
}

fn generic_list(generics: &[ObjectTypeParameter], names: &[String]) -> String {
    if generics.is_empty() {
        return String::new();
    }
    let entries = generics
        .iter()
        .zip(names)
        .map(|(g, name)| match g.variance {
            Some(ObjectVariance::In) => format!("in {name}"),
            Some(ObjectVariance::Out) => format!("out {name}"),
            None => name.clone(),
        })
        .collect::<Vec<_>>();
    format!("<{}>", entries.join(", "))
}

fn bounds(generics: &[ObjectTypeParameter], names: &[String], scope: &[String]) -> Result<String> {
    let mut result = String::new();
    for (generic, name) in generics.iter().zip(names) {
        if generic.constraints.is_empty() {
            continue;
        }
        let bounds = generic
            .constraints
            .iter()
            .map(|bound| match bound.as_str() {
                "class" | "struct" | "new()" => Ok(bound.clone()),
                _ => ty(bound, scope),
            })
            .collect::<Result<Vec<_>>>()?;
        write!(result, " where {name} : {}", bounds.join(", ")).unwrap();
    }
    Ok(result)
}

fn params(
    parameters: &[(String, String)],
    shape: Option<&ObjectMethodDeclaration>,
    scope: &[String],
) -> Result<String> {
    parameters
        .iter()
        .enumerate()
        .map(|(i, (n, t))| {
            let pass = shape.and_then(|s| s.passes.get(i).copied().flatten());
            let variadic = shape.is_some_and(|s| s.variadic && i + 1 == parameters.len());
            if variadic && pass.is_some() {
                return Err("invalid variadic parameter passing".into());
            }
            let prefix = if variadic { "params " } else { "" };
            let pass = pass.map_or_else(String::new, |p| format!("{} ", p.keyword()));
            Ok(format!("{prefix}{pass}{} {}", ty(t, scope)?, name(n)?))
        })
        .collect::<Result<Vec<_>>>()
        .map(|p| p.join(", "))
}

fn method(member: &ObjectMember, owner: &[String]) -> Result<String> {
    let shape = member.declaration.as_ref();
    let generics = shape.map_or(&[][..], |s| s.generics.as_slice());
    let names = generic_names(generics)?;
    if names.iter().any(|name| owner.contains(name)) {
        return Err("ambiguous generic parameter shadowing in imported interface".into());
    }
    let mut scope = owner.to_vec();
    scope.extend(names.iter().cloned());
    let prefix = if shape.is_some_and(|s| s.readonly) {
        "readonly "
    } else {
        ""
    };
    let asynchronous = if shape.is_some_and(|s| s.asynchronous) {
        "async "
    } else {
        ""
    };
    Ok(format!(
        "{prefix}{asynchronous}{} {}{}({}){};",
        ty(&member.result, &scope)?,
        name(&member.name)?,
        generic_list(generics, &names),
        params(&member.parameters, shape, &scope)?,
        bounds(generics, &names, &scope)?
    ))
}

#[derive(Default)]
struct Accessors<'a> {
    get: Option<&'a ObjectMember>,
    set: Option<&'a ObjectMember>,
}

impl<'a> Accessors<'a> {
    fn insert(&mut self, member: &'a ObjectMember) -> Result<()> {
        let slot = match member.kind {
            ObjectMemberKind::PropertyGet | ObjectMemberKind::IndexGet => &mut self.get,
            ObjectMemberKind::PropertySet | ObjectMemberKind::IndexSet => &mut self.set,
            _ => return Err("expected interface accessor".into()),
        };
        if slot.replace(member).is_some() {
            return Err("duplicate interface accessor".into());
        }
        Ok(())
    }

    fn emit(&self, property: Option<&str>, scope: &[String]) -> Result<String> {
        let read = self.get;
        let write = self.set;
        let first = read.or(write).ok_or("empty interface accessor")?;
        let ix = property.is_none();
        let indices = if let Some(get) = read {
            get.parameters.as_slice()
        } else {
            let set = write.unwrap();
            set.parameters
                .get(
                    ..set
                        .parameters
                        .len()
                        .checked_sub(1)
                        .ok_or("setter missing value")?,
                )
                .ok_or("setter missing value")?
        };
        let value = if let Some(get) = read {
            if get.result == "void" {
                return Err("getter missing result".into());
            }
            get.result.as_str()
        } else {
            write
                .unwrap()
                .parameters
                .last()
                .ok_or("setter missing value")?
                .1
                .as_str()
        };
        if let Some(set) = write {
            let (last, prefix) = set.parameters.split_last().ok_or("setter missing value")?;
            if set.result != "void" || last.0 != "value" || last.1 != value || prefix != indices {
                return Err("incompatible interface accessor signatures".into());
            }
        }
        if (!ix && !indices.is_empty()) || (ix && indices.is_empty()) {
            return Err("invalid interface accessor parameters".into());
        }
        // Accessors do not carry method generics or async semantics. A
        // readonly indexer modifier is shared by both synthesized slots.
        let readonly = first.declaration.as_ref().is_some_and(|s| s.readonly);
        for member in [read, write].into_iter().flatten() {
            if let Some(s) = &member.declaration
                && (!ix
                    || !s.generics.is_empty()
                    || s.asynchronous
                    || s.variadic
                    || s.readonly != readonly
                    || s.passes.iter().any(Option::is_some))
            {
                return Err("unsupported interface accessor modifiers".into());
            }
        }
        let declaration = if let Some(property) = property {
            name(property)?
        } else {
            format!("this[{}]", params(indices, None, scope)?)
        };
        let get = if read.is_some() { "get; " } else { "" };
        let set = if write.is_some() { "set; " } else { "" };
        let prefix = if readonly { "readonly " } else { "" };
        Ok(format!(
            "{prefix}{} {declaration} {{ {get}{set}}}",
            ty(value, scope)?
        ))
    }
}

/// One generated source file; the template must be checked and self-owned.
/// It is not a provider implementation and must not manufacture a live slot.
pub(super) fn emit(template: &ObjectInterfaceTemplate) -> Result<GeneratedFile> {
    super::validate_template(template)?;
    let owner = generic_names(&template.generics)?;
    let namespace = template
        .namespace
        .iter()
        .map(|n| name(n))
        .collect::<Result<Vec<_>>>()?;
    let mut source = String::new();
    if !namespace.is_empty() {
        writeln!(source, "namespace {};\n", namespace.join(".")).unwrap();
    }
    write!(
        source,
        "public interface {}{}",
        name(&template.name)?,
        generic_list(&template.generics, &owner)
    )
    .unwrap();
    if !template.bases.is_empty() {
        let bases = template
            .bases
            .iter()
            .map(|b| ty(b, &owner))
            .collect::<Result<Vec<_>>>()?;
        write!(source, " : {}", bases.join(", ")).unwrap();
    }
    writeln!(source, "{} {{", bounds(&template.generics, &owner, &owner)?).unwrap();
    let mut properties = BTreeMap::<&str, Accessors<'_>>::new();
    let mut indexers = BTreeMap::<Vec<&str>, Accessors<'_>>::new();
    for member in &template.members {
        match member.kind {
            ObjectMemberKind::Method => {
                writeln!(source, "    {}", method(member, &owner)?).unwrap()
            }
            ObjectMemberKind::PropertyGet | ObjectMemberKind::PropertySet => {
                properties.entry(&member.name).or_default().insert(member)?;
            }
            ObjectMemberKind::IndexGet | ObjectMemberKind::IndexSet => {
                let (word, args) = if member.kind == ObjectMemberKind::IndexGet {
                    (words::get::WORD.text, member.parameters.as_slice())
                } else {
                    (
                        words::set::WORD.text,
                        member
                            .parameters
                            .split_last()
                            .ok_or("index setter missing value")?
                            .1,
                    )
                };
                if member.name != ast::accessor_name(word) {
                    return Err("invalid canonical indexer accessor name".into());
                }
                let index = args.iter().map(|(_, ty)| ty.as_str()).collect();
                indexers.entry(index).or_default().insert(member)?;
            }
        }
    }
    for (property, accessors) in properties {
        writeln!(source, "    {}", accessors.emit(Some(property), &owner)?).unwrap();
    }
    for accessors in indexers.values() {
        writeln!(source, "    {}", accessors.emit(None, &owner)?).unwrap();
    }
    source.push_str("}\n");
    let file = format!("{}.g.ys", template.name);
    let parsed = parse(&file, &source);
    let expected_decls = if namespace.is_empty() { 1 } else { 2 };
    if !parsed.problems.is_empty()
        || parsed.file.decls.len() != expected_decls
        || !matches!(parsed.file.decls.last().map(|d| &d.kind), Some(ast::DeclKind::Type { word, name, .. }) if word.text == words::interface::WORD.text && name.text == template.name)
    {
        return Err(format!("invalid generated interface {}", template.identity));
    }
    Ok(GeneratedFile { name: file, source })
}
