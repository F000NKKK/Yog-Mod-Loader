//! Native positional records with transitively immutable scalar payloads.
//! No object identity, escaping references, mutable components or implicit
//! cloning are introduced into this subset.
use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Checked, Type,
    ast::{self, Decl, DeclKind, Expr, ExprKind, MethodBody, Modifier, Param, TypeKind},
};

use super::{Result, RustSource, emit};

#[derive(Default)]
pub(super) struct Records<'a> {
    shapes: BTreeMap<&'a str, &'a [Param]>,
    methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

impl<'a> Records<'a> {
    pub(super) fn collect(units: impl IntoIterator<Item = &'a Checked>) -> Self {
        let mut pending = BTreeMap::new();
        for unit in units {
            if let Some(decl) = super::single_native_type(unit)
                && let Ok((name, params, body)) = shape(decl)
            {
                pending.insert(name, (params, body));
            }
        }
        let mut records = Self::default();
        loop {
            let previous = records.shapes.len();
            for (&name, &(params, body)) in &pending {
                if params.iter().all(|p| records.declared_type(&p.ty).is_ok()) {
                    records.shapes.insert(name, params);
                    records.methods.insert(
                        name,
                        body.iter()
                            .filter_map(|member| {
                                if let DeclKind::Method(method) = &member.kind
                                    && member.has(Modifier::Readonly)
                                {
                                    Some(method.name.text.as_str())
                                } else {
                                    None
                                }
                            })
                            .collect(),
                    );
                }
            }
            if previous == records.shapes.len() {
                return records;
            }
        }
    }

    pub(super) fn bind(&self, scope: &mut emit::Scope<'a>) {
        scope.record_types.extend(self.shapes.keys().copied());
        scope
            .record_fields
            .extend(self.shapes.iter().map(|(&name, params)| {
                (
                    name,
                    params
                        .iter()
                        .map(|param| param.name.text.as_str())
                        .collect(),
                )
            }));
        scope.record_methods.clone_from(&self.methods);
    }

    fn declared_type(&self, ty: &ast::Type) -> Result<String> {
        match &ty.kind {
            TypeKind::Path { path, args } if path.len() == 1 && args.is_empty() => {
                let name = path[0].text.as_str();
                match name {
                    "i32" | "i64" | "f32" | "bool" => Ok(name.into()),
                    _ if self.shapes.contains_key(name) => {
                        emit::ident("Ys", name)?;
                        Ok(format!("Ys{name}"))
                    }
                    _ => Err(format!("unsupported native record component: {name}")),
                }
            }
            _ => Err("native records require immutable scalar or value-record components".into()),
        }
    }

    fn checked_type(&self, ty: &Type) -> Result<String> {
        match ty {
            Type::I32 => Ok("i32".into()),
            Type::I64 => Ok("i64".into()),
            Type::F32 => Ok("f32".into()),
            Type::Bool => Ok("bool".into()),
            Type::Own(name, args) if args.is_empty() && self.shapes.contains_key(name.as_str()) => {
                Ok(format!("Ys{name}"))
            }
            _ => Err("unsupported native record expression type".into()),
        }
    }

    pub(super) fn source(&self, checked: &Checked, declaration: &Decl) -> Result<RustSource> {
        let (name, components, body) = shape(declaration)?;
        if !self.shapes.contains_key(name) {
            return Err("native record contains unsupported or recursive components".into());
        }
        let mut layout = String::new();
        let mut args = Vec::new();
        let mut fields = Vec::new();
        let mut methods = String::new();
        let mut names = BTreeSet::new();
        let mut scope = emit::Scope {
            owner: Some(name),
            instance_receiver: true,
            readonly_receiver: true,
            ..Default::default()
        };
        self.bind(&mut scope);
        for part in components {
            let member = part.name.text.as_str();
            let field = emit::ident("f", member)?;
            let arg = emit::ident("v", member)?;
            let getter = emit::ident("ys", member)?;
            let kind = self.declared_type(&part.ty)?;
            if !names.insert(member) {
                return Err("duplicate native record member".into());
            }
            scope.fields.insert(member);
            layout.push_str(&format!("{field}: {kind},\n"));
            args.push(format!("{arg}: {kind}"));
            fields.push(format!("{field}: {arg}"));
            methods.push_str(&format!(
                "pub fn {getter}(&self) -> {kind} {{ self.{field} }}\n"
            ));
        }
        for member in body {
            let DeclKind::Method(method) = &member.kind else {
                return Err("native positional records support only readonly methods".into());
            };
            if !member.has(Modifier::Readonly)
                || !member.attributes.is_empty()
                || member.modifiers.iter().any(|m| {
                    !matches!(m, Modifier::Readonly | Modifier::Public | Modifier::Private)
                })
                || method.explicit.is_some()
                || !method.generics.is_empty()
                || !method.constraints.is_empty()
                || method.requires.is_some()
                || !names.insert(&method.name.text)
            {
                return Err("unsupported native record method signature".into());
            }
            let ret = self.declared_type(
                method
                    .ret
                    .as_ref()
                    .ok_or("native record method requires a result")?,
            )?;
            let Some(MethodBody::Expr(value)) = &method.body else {
                return Err("native record method requires an expression body".into());
            };
            let mut params = vec!["&self".to_string()];
            scope.record_parameters =
                Some(method.params.iter().map(|p| p.name.text.as_str()).collect());
            for param in &method.params {
                check_param(param)?;
                params.push(format!(
                    "{}: {}",
                    emit::ident("v", &param.name.text)?,
                    self.declared_type(&param.ty)?
                ));
            }
            if self.checked_type(
                checked
                    .types
                    .of(value)
                    .ok_or("unchecked native record result")?,
            )? != ret
            {
                return Err("native record method requires an exact result type".into());
            }
            let value = self.expression(value, checked, &scope)?;
            let visibility = if member.has(Modifier::Public) {
                "pub "
            } else {
                ""
            };
            methods.push_str(&format!(
                "{visibility}fn {}({}) -> {ret} {{ {value} }}\n",
                emit::ident("ys", &method.name.text)?,
                params.join(", ")
            ));
        }
        let code = format!(
            "#[derive(Clone, Copy)]\n#[allow(non_snake_case)]\npub struct Ys{name} {{\n{layout}}}\n#[allow(non_snake_case, unused_parens)]\nimpl Ys{name} {{\npub fn new({}) -> Self {{ Self {{ {} }} }}\n{methods}}}\n",
            args.join(", "),
            fields.join(", "),
        );
        Ok(RustSource::new(code, BTreeMap::new()))
    }

    fn expression(
        &self,
        expr: &Expr,
        checked: &Checked,
        scope: &emit::Scope<'_>,
    ) -> Result<String> {
        if checked.types.operator(expr).is_some() || checked.types.conversion(expr).is_some() {
            return Err(
                "native record expressions require exact types and built-in operations".into(),
            );
        }
        match &expr.kind {
            ExprKind::Ident(name)
                if scope
                    .record_parameters
                    .as_ref()
                    .is_some_and(|p| p.contains(name.as_str())) =>
            {
                emit::ident("v", name)
            }
            ExprKind::Ident(name) if scope.fields.contains(name.as_str()) => {
                Ok(format!("self.{}", emit::ident("f", name)?))
            }
            ExprKind::New {
                ty: Some(ty),
                args: Some(args),
                init,
                items,
            } if init.is_empty() && items.is_empty() => {
                let TypeKind::Path {
                    path,
                    args: generics,
                } = &ty.kind
                else {
                    return Err("unsupported native record constructor".into());
                };
                if path.len() != 1 || !generics.is_empty() {
                    return Err("unsupported native record constructor".into());
                }
                let name = path[0].text.as_str();
                let parts = self
                    .shapes
                    .get(name)
                    .ok_or("not a supported native record constructor")?;
                if args.len() != parts.len() {
                    return Err(
                        "native record construction needs every positional component".into(),
                    );
                }
                let values = args
                    .iter()
                    .zip(*parts)
                    .map(|(arg, part)| {
                        if arg.name.is_some()
                            || arg.pass.is_some()
                            || self.checked_type(
                                checked
                                    .types
                                    .of(&arg.value)
                                    .ok_or("unchecked record argument")?,
                            )? != self.declared_type(&part.ty)?
                        {
                            return Err(
                                "native record construction requires exact positional values"
                                    .into(),
                            );
                        }
                        self.expression(&arg.value, checked, scope)
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("Ys{name}::new({})", values.join(", ")))
            }
            // Delegate scalar expressions to the existing checked native emitter.
            // User-defined record equality, casts and identity are not lowered.
            _ => {
                let kind = checked
                    .types
                    .of(expr)
                    .ok_or("unchecked native record expression")?;
                let scalar = matches!(kind, Type::I32 | Type::I64 | Type::F32 | Type::Bool);
                let projection =
                    matches!(expr.kind, ExprKind::Member { .. } | ExprKind::Call { .. })
                        && scope.record_name(kind).is_some();
                if !(scalar || projection) {
                    return Err("unsupported native record expression".into());
                }
                emit::expression(expr, &checked.types, scope)
            }
        }
    }
}

fn check_param(p: &Param) -> Result<()> {
    emit::ident("v", &p.name.text)?;
    if p.extension || p.params || p.pass.is_some() || p.lifetime.is_some() || p.default.is_some() {
        return Err("native records require ordinary positional parameters".into());
    }
    Ok(())
}

fn shape(decl: &Decl) -> Result<(&str, &[Param], &[Decl])> {
    let DeclKind::Type {
        word,
        name,
        header,
        body,
        ..
    } = &decl.kind
    else {
        return Err("expected native record".into());
    };
    if word.text != "record"
        || !decl.attributes.is_empty()
        || decl
            .modifiers
            .iter()
            .any(|m| !matches!(m, Modifier::Public | Modifier::Sealed))
        || !header.generics.is_empty()
        || !header.bases.is_empty()
        || !header.constraints.is_empty()
        || !header.has.is_empty()
    {
        return Err("native record requires a plain positional record".into());
    }
    emit::ident("Ys", &name.text)?;
    let params = header
        .ctor
        .as_deref()
        .ok_or("native record requires positional components")?;
    for p in params {
        check_param(p)?;
    }
    Ok((&name.text, params, body))
}
