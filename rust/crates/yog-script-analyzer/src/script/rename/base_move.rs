//! Conservative movement of a receiver-independent implementation to its base.
use std::path::Path;

use yog_script_analyze::{
    Env,
    ast::{
        Decl, DeclKind, Expr, ExprKind, MethodBody, Modifier, Name, Param, Stmt, Type, TypeHeader,
        TypeKind, UnOp,
    },
    token::Span,
};

use super::{Identity, ScriptProject, Snapshot, declaration_line_span, verify_mapped};
use crate::script::OpenSources;

pub(crate) struct BaseMove {
    pub(crate) title: String,
    pub(crate) at: u32,
    pub(crate) removed: Span,
    pub(crate) text: String,
}

fn primitive(ty: &Type) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args }
        if args.is_empty() && path.len() == 1
        && matches!(path[0].text.as_str(), "bool" | "char" | "string" | "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" | "decimal"))
}

fn pure(expr: &Expr, params: &[Param]) -> bool {
    match &expr.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::RawStr(_) => true,
        ExprKind::Ident(name) => params.iter().any(|p| p.name.text == *name),
        ExprKind::Unary { op, expr } => {
            matches!(op, UnOp::Neg | UnOp::Not | UnOp::BitNot) && pure(expr, params)
        }
        ExprKind::Binary { left, right, .. } => pure(left, params) && pure(right, params),
        ExprKind::Conditional {
            cond,
            then,
            otherwise,
        } => pure(cond, params) && pure(then, params) && pure(otherwise, params),
        ExprKind::Cast { ty, expr } => primitive(ty) && pure(expr, params),
        _ => false,
    }
}

fn pure_body(body: &MethodBody, params: &[Param]) -> bool {
    match body {
        MethodBody::Expr(expr) => pure(expr, params),
        MethodBody::Block(block) => matches!(block.stmts.as_slice(),
            [Stmt::Return(Some(expr), _)] if pure(expr, params)),
    }
}

fn independent_member(decl: &Decl) -> Option<&Name> {
    if !decl.attributes.is_empty() || decl.modifiers.as_slice() != [Modifier::Public] {
        return None;
    }
    match &decl.kind {
        DeclKind::Method(m)
            if m.generics.is_empty()
                && m.constraints.is_empty()
                && m.explicit.is_none()
                && m.requires.is_none()
                && m.ret.as_ref().is_some_and(primitive)
                && m.params.iter().all(|p| {
                    primitive(&p.ty)
                        && !p.extension
                        && !p.params
                        && p.pass.is_none()
                        && p.lifetime.is_none()
                        && p.default.is_none()
                })
                && m.body
                    .as_ref()
                    .is_some_and(|body| pure_body(body, &m.params)) =>
        {
            Some(&m.name)
        }
        DeclKind::Property {
            ty,
            name,
            accessors,
            value,
            explicit,
        } if primitive(ty) && value.is_none() && explicit.is_none() => {
            let [getter] = accessors.as_slice() else {
                return None;
            };
            (getter.name.text == "get"
                && getter
                    .body
                    .as_ref()
                    .is_some_and(|body| pure_body(body, &[])))
            .then_some(name)
        }
        _ => None,
    }
}

fn class(decl: &Decl) -> Option<(&Name, &TypeHeader, &[Decl])> {
    let DeclKind::Type {
        word,
        name,
        header,
        body,
        ..
    } = &decl.kind
    else {
        return None;
    };
    (word.text == "class"
        && decl.attributes.is_empty()
        && decl
            .modifiers
            .iter()
            .all(|m| matches!(m, Modifier::Public | Modifier::Internal | Modifier::Sealed))
        && header.generics.is_empty()
        && header.constraints.is_empty()
        && header.has.is_empty()
        && header.ctor.is_none())
    .then_some((name, header, body))
}

fn selected(decls: &[Decl], selection: Span) -> Option<(&Decl, &Decl, &Name)> {
    for decl in decls {
        let Some((_, _, body)) = class(decl) else {
            continue;
        };
        for member in body {
            let Some(name) = independent_member(member) else {
                continue;
            };
            if name.span.start <= selection.start && selection.end <= name.span.end {
                return Some((decl, member, name));
            }
        }
    }
    None
}

fn existing_name(decl: &Decl, name: &str) -> bool {
    match &decl.kind {
        DeclKind::Method(m) => m.name.text == name,
        DeclKind::Field(f) => f.name.text == name,
        DeclKind::Property { name: n, .. }
        | DeclKind::Event { name: n, .. }
        | DeclKind::Type { name: n, .. }
        | DeclKind::Enum { name: n, .. } => n.text == name,
        // Conservatively reject unknown members of the prospective base.
        _ => true,
    }
}

fn unique_base<'a>(
    name: &str,
    text: &str,
    env: Env<'_>,
    decls: &'a [Decl],
    derived: &Decl,
    member: &Name,
) -> Option<&'a Decl> {
    let (derived_name, header, body) = class(derived)?;
    let [base] = header.bases.as_slice() else {
        return None;
    };
    let TypeKind::Path { path, args } = &base.kind else {
        return None;
    };
    let [written] = path.as_slice() else {
        return None;
    };
    if !args.is_empty()
        || body
            .iter()
            .filter(|d| existing_name(d, &member.text))
            .count()
            != 1
    {
        return None;
    }
    let base_target =
        yog_script_analyze::type_definition(name, text, written.span.start as usize, env)?;
    if base_target.source.is_some() {
        return None;
    }
    let base_decl = decls
        .iter()
        .find(|d| class(d).is_some_and(|(n, _, _)| n.span == base_target.span))?;
    let (base_name, header, members) = class(base_decl)?;
    if !header.bases.is_empty() || members.iter().any(|d| existing_name(d, &member.text)) {
        return None;
    }
    let hierarchy =
        yog_script_analyze::type_hierarchy(name, text, base_name.span.start as usize, env)?;
    let [subtype] = hierarchy.subtypes.as_slice() else {
        return None;
    };
    if subtype.declaration.source.is_some() || subtype.declaration.span != derived_name.span {
        return None;
    }
    let derived_hierarchy =
        yog_script_analyze::type_hierarchy(name, text, derived_name.span.start as usize, env)?;
    derived_hierarchy.subtypes.is_empty().then_some(base_decl)
}

fn closing_line(text: &str, decl: &Decl) -> Option<u32> {
    let close = (decl.span.end as usize).checked_sub(1)?;
    if text.get(close..close + 1)? != "}" {
        return None;
    }
    let start = text.get(..close)?.rfind('\n').map_or(0, |i| i + 1);
    if !text.get(start..close)?.trim().is_empty() {
        return None;
    }
    u32::try_from(start).ok()
}

struct Within {
    source: usize,
    removed: Span,
    at: u32,
}

impl Within {
    fn map(&self, id: Identity) -> Option<Identity> {
        if id.source != self.source {
            return Some(id);
        }
        let span = id.span;
        let width = self.removed.end.checked_sub(self.removed.start)?;
        let before = self.at < self.removed.start;
        let new_start = if before {
            self.at
        } else {
            self.at.checked_sub(width)?
        };
        let mapped = if span.start >= self.removed.start && span.end <= self.removed.end {
            Span {
                start: new_start.checked_add(span.start - self.removed.start)?,
                end: new_start.checked_add(span.end - self.removed.start)?,
            }
        } else if before && span.start >= self.at && span.end <= self.removed.start {
            Span {
                start: span.start.checked_add(width)?,
                end: span.end.checked_add(width)?,
            }
        } else if !before && span.start >= self.removed.end && span.end <= self.at {
            Span {
                start: span.start.checked_sub(width)?,
                end: span.end.checked_sub(width)?,
            }
        } else if span.end <= self.at.min(self.removed.start)
            || span.start >= self.at.max(self.removed.end)
        {
            span
        } else {
            return None;
        };
        Some(Identity {
            source: id.source,
            span: mapped,
        })
    }
}

pub(crate) fn pull_base_member(
    path: &str,
    text: &str,
    selection: Span,
    opened: &OpenSources<'_>,
) -> Option<BaseMove> {
    let snapshot = Snapshot::read(Path::new(path), text, opened)?;
    if snapshot.sources.iter().any(|(name, source)| {
        !snapshot
            .root
            .join(name)
            .starts_with(snapshot.root.join(crate::script::SOURCES))
            || !yog_script_analyze::method_family_source_safe(name, source)
    }) {
        return None;
    }
    let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
    let name = &snapshot.sources[snapshot.selected].0;
    let (_, decls) = project.decls.iter().find(|(p, _)| p == name)?;
    if decls.iter().any(|d| {
        matches!(
            &d.kind,
            DeclKind::Namespace { .. } | DeclKind::Using { .. } | DeclKind::Alias { .. }
        )
    }) {
        return None;
    }
    let others = project.other_declarations(name);
    let env = Env {
        files: Some(&project.files),
        to_server: project.to_server,
        others: &others,
        ..Default::default()
    };
    let (derived, member, member_name) = selected(decls, selection)?;
    if matches!(
        member_name.text.as_str(),
        "Equals" | "GetHashCode" | "GetType" | "ToString"
    ) {
        return None;
    }
    let base = unique_base(name, text, env, decls, derived, member_name)?;
    let (base_name, _, _) = class(base)?;
    let at = closing_line(text, base)?;
    let removed = declaration_line_span(text, member)?;
    if (removed.start..=removed.end).contains(&at) {
        return None;
    }
    let content = text
        .get(removed.start as usize..removed.end as usize)?
        .to_owned();
    verify_move(&snapshot, at, removed, &content)?;
    Some(BaseMove {
        title: format!("Pull implementation up to {}", base_name.text),
        at,
        removed,
        text: content,
    })
}

fn verify_move(snapshot: &Snapshot, at: u32, removed: Span, content: &str) -> Option<()> {
    let mut after = snapshot.sources.clone();
    let changed = &mut after[snapshot.selected].1;
    changed.replace_range(removed.start as usize..removed.end as usize, "");
    let actual = if at < removed.start {
        at
    } else {
        at - (removed.end - removed.start)
    };
    changed.insert_str(actual as usize, content);
    let mapping = Within {
        source: snapshot.selected,
        removed,
        at,
    };
    verify_mapped(&snapshot.root, &snapshot.sources, &after, |id| {
        mapping.map(id)
    })
}
