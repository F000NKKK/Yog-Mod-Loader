//! Attributes (`ys.md` §3, Attributes and macros): `[Name(args)]` names a
//! class inheriting `System.Attribute`, made with its constructor's
//! arguments — constants, as C#'s.

use yog_ids::script_problem;

use super::Checker;
use super::model::Type;
use crate::ast::{self, Attribute, TypeKind};
use crate::source::token::Span;
use yog_script_ids::system::{IMPORT, LOGGER_MESSAGE, RESULT, SERVICE, TRY_IMPORT};

/// The class every attribute class inherits.
use yog_script_ids::system::ATTRIBUTE;

enum AttributeCheck {
    Full,
    Header,
}

impl Checker<'_, '_, '_> {
    /// Recover only authored attribute headers in the parser's remaining
    /// declarations. Unrelated broken bodies do not erase resolved metadata.
    pub(super) fn attribute_headers(&mut self, declarations: &[ast::Decl]) {
        for declaration in declarations {
            for attribute in &declaration.attributes {
                self.attribute(attribute, AttributeCheck::Header);
            }
            if let ast::DeclKind::Namespace { path, body } = &declaration.kind {
                let path: Vec<_> = path.iter().map(|name| name.text.clone()).collect();
                match body {
                    None => self.ns = [self.ns.clone(), path].concat(),
                    Some(body) => {
                        let inner = [self.ns.clone(), path].concat();
                        let outer = std::mem::replace(&mut self.ns, inner);
                        self.attribute_headers(body);
                        self.ns = outer;
                    }
                }
            } else {
                self.attribute_headers(declaration.kind.members());
            }
        }
    }

    pub(super) fn attributes(&mut self, attributes: &[Attribute]) {
        for a in attributes {
            self.attribute(a, AttributeCheck::Full);
        }
    }

    fn attribute(&mut self, a: &Attribute, mode: AttributeCheck) {
        let (Some(first), Some(last)) = (a.path.first(), a.path.last()) else {
            return;
        };
        let at = first.span.to(last.span);
        if self.capture_attribute_completion(&a.path) {
            return;
        }
        let written = ast::Type {
            kind: TypeKind::Path {
                path: a.path.clone(),
                args: Vec::new(),
            },
            span: at,
        };
        let t = self.type_of(&written);
        let Type::Own(class, _) = &t else {
            if t.known() {
                self.not_attribute(&last.text, at);
            }
            return;
        };
        if !self.own.is_a(class, ATTRIBUTE) {
            return self.not_attribute(class, at);
        }
        let params = self
            .own
            .named(class)
            .map(|(_, o)| o.ctor.clone())
            .unwrap_or_default();
        self.types
            .mark(last.span, crate::SemanticKind::Decorator, &last.text);
        if let Some((target, origin)) = self.own.declaration(class, 0) {
            self.types.mark_symbol_definition(
                last.span,
                target,
                origin,
                crate::SemanticKind::Decorator,
            );
        }
        let context = self.context_of(class, &[]);
        if self.types.collects_semantics()
            || self
                .signature_argument(crate::parser::CallTarget::Attribute(at))
                .is_some()
        {
            let sig = self.in_context(&context, |c| c.ctor_signature(&params));
            let display =
                super::signature::display_signature(class.clone(), &params, &sig, 0, None);
            if self.types.collects_semantics() {
                let docs = self
                    .own
                    .named(class)
                    .and_then(|(_, own)| own.documentation.clone());
                self.types.mark_attribute_details((
                    last.span,
                    last.text.clone(),
                    docs,
                    display.label,
                ));
                let args: Vec<_> = a.args.iter().collect();
                self.capture_parameter_hints(&params, &args, 0, None, last.span.end);
            }
            if self
                .signature_argument(crate::parser::CallTarget::Attribute(at))
                .is_some()
            {
                let args: Vec<_> = a.args.iter().collect();
                let given: Vec<_> = args.iter().map(|arg| self.expr(&arg.value)).collect();
                self.save_signature_help(
                    crate::parser::CallTarget::Attribute(at),
                    (&given, &args),
                    0,
                    std::iter::once((class.clone(), params.as_slice(), &sig)),
                );
            }
        }
        if matches!(mode, AttributeCheck::Header) {
            return;
        }
        // `[Derive(Clone)]` names macros, not values: a class without a
        // constructor takes what its macro reads.
        if params.is_empty() {
            return;
        }
        if a.args.len() > params.len() {
            self.report.error(
                script_problem::WRONG_ARGS,
                at,
                format!("`{class}` takes {} arguments", params.len()),
            );
        }
        for (arg, p) in a.args.iter().zip(&params) {
            let wanted = self.type_of(&p.ty);
            self.fits(&arg.value, &wanted);
        }
    }

    /// An `extern` method is a call on the bus: it says where.
    pub(super) fn extern_has_service(&mut self, d: &crate::ast::Decl) {
        let crate::ast::DeclKind::Method(m) = &d.kind else {
            return;
        };
        let addresses = d
            .attributes
            .iter()
            .filter(|a| {
                a.path
                    .last()
                    .is_some_and(|n| matches!(n.text.as_str(), SERVICE | IMPORT | TRY_IMPORT))
            })
            .count();
        let extern_method = d.has(crate::ast::Modifier::Extern);
        if addresses != usize::from(extern_method) {
            self.report.error(
                script_problem::ATTRIBUTE,
                m.name.span,
                format!("an `extern` method needs exactly one `[{SERVICE}]`, `[{IMPORT}]` or `[{TRY_IMPORT}]` bus address; these attributes require `extern`"),
            );
        }
        if d.attributes
            .iter()
            .any(|a| a.path.last().is_some_and(|n| n.text == TRY_IMPORT))
        {
            let reply = m.ret.as_ref().map(|t| self.type_of(t));
            if !self.own.get(TRY_IMPORT, 0).is_some_and(|ty| ty.library) {
                self.report.error(
                    script_problem::ATTRIBUTE,
                    m.name.span,
                    format!("`[{TRY_IMPORT}]` must resolve to the bundled Yog.Native attribute"),
                );
            }
            if !self.types.library_result()
                || !matches!(reply, Some(Type::Nullable(inner)) if matches!(inner.as_ref(),
                    Type::Own(name, args) if name == RESULT && args.len() == 2))
            {
                self.report.error(
                    script_problem::ATTRIBUTE,
                    m.name.span,
                    format!("`[{TRY_IMPORT}]` requires a nullable System.Result<T, E>? reply"),
                );
            }
        }
    }

    /// A `partial` method is one a generator wrote (its attribute taken):
    /// one left is one nothing generates.
    pub(super) fn partial_generated(&mut self, d: &crate::ast::Decl) {
        if let crate::ast::DeclKind::Method(m) = &d.kind
            && d.has(crate::ast::Modifier::Partial)
        {
            self.report.error(
                script_problem::LOGGER_MESSAGE,
                m.name.span,
                format!("a `partial` method's body is generated: `[{LOGGER_MESSAGE}(…)]` on it"),
            );
        }
    }

    fn not_attribute(&mut self, name: &str, at: Span) {
        self.report.error(
            script_problem::ATTRIBUTE,
            at,
            format!("`{name}` isn't an attribute: an attribute is a class inheriting `System.{ATTRIBUTE}`"),
        );
    }
}
