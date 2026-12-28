//! Bind the ordinary Yog event surface to checked native mod constructors.
//! The handler sees scalar and borrowed text values from the decoded event, not an owned host
//! object. Registration remains in the project crate, just like providers.
use std::collections::BTreeMap;

use yog_script_analyze::{
    Checked, Type, Types,
    ast::{BinOp, Decl, DeclKind, ExprKind, Method, Modifier, Stmt},
    yog::{self, NativeEvent, NativeEventField},
};

use super::{Result, emit};

/// A checked native event subscription in authored constructor order.
#[derive(Clone, Debug)]
pub struct Subscription {
    pub rust_type: String,
    pub symbol: String,
    /// A registration-owned instance, shared only by this mod's handlers.
    pub state: Option<String>,
    /// Scalar and borrowed text projections in generated callback order.
    pub fields: Vec<NativeEventField>,
}

impl Subscription {
    fn new(
        event: &NativeEvent,
        method: &Method,
        state_type: Option<&str>,
        is_static: bool,
    ) -> Result<Self> {
        let fields = projected_fields(event).cloned().collect();
        let method = emit::ident("ys", &method.name.text)?;
        let symbol = match (state_type, is_static) {
            (Some(owner), true) => format!("{owner}::{method}"),
            _ => method,
        };
        Ok(Self {
            rust_type: event.rust_type.clone(),
            symbol,
            state: if is_static {
                None
            } else {
                state_type.map(str::to_owned)
            },
            fields,
        })
    }
}

/// Registration statements can be collected before emitting any methods;
/// a handler's event parameter is projected to scalars and borrowed text.
pub(super) struct Events {
    subscriptions: Vec<Subscription>,
    handlers: BTreeMap<String, NativeEvent>,
}

impl Events {
    pub(super) fn read(
        body: &[Decl],
        checked: &Checked,
        owner: &str,
        state_type: Option<&str>,
    ) -> Result<Self> {
        let mut out = Self {
            subscriptions: Vec::new(),
            handlers: BTreeMap::new(),
        };
        let mut constructor = false;
        for decl in body {
            let DeclKind::Ctor(ctor) = &decl.kind else {
                continue;
            };
            if constructor
                || !decl.attributes.is_empty()
                || decl
                    .modifiers
                    .iter()
                    .any(|m| !matches!(m, Modifier::Public | Modifier::Private))
                || ctor.name.text != owner
                || !ctor.params.is_empty()
                || ctor.chain.is_some()
            {
                return Err("native events require a single parameterless mod constructor".into());
            }
            constructor = true;
            for stmt in &ctor.body.stmts {
                out.subscribe(stmt, body, &checked.types, owner, state_type)?;
            }
        }
        Ok(out)
    }

    fn subscribe(
        &mut self,
        stmt: &Stmt,
        body: &[Decl],
        types: &Types,
        owner: &str,
        state_type: Option<&str>,
    ) -> Result<()> {
        let Stmt::Assign {
            place,
            op: Some(BinOp::Add),
            value,
        } = stmt
        else {
            return Err("native constructor supports only direct SDK event subscriptions".into());
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &place.kind
        else {
            return Err("native constructor requires an SDK event member".into());
        };
        let Some(Type::Yog(group)) = types.of(expr) else {
            return Err("native constructor requires an SDK event group".into());
        };
        let event = yog::native_event(group, &name.text).ok_or("unknown native SDK event")?;
        if event.keyed {
            return Err("native keyed event subscriptions need explicit key support".into());
        }
        let ExprKind::Ident(handler) = &value.kind else {
            return Err("native event requires a checked mod method group".into());
        };
        let selected = types
            .method(value)
            .ok_or("native event handler is not a resolved method")?;
        let payload = Type::Yog(event.arguments.clone());
        if selected.owner.as_deref() != Some(owner)
            || selected.name != *handler
            || selected.params.as_slice() != std::slice::from_ref(&payload)
            || selected.ret != Type::Void
            || selected.generics != 0
            || !matches!(types.of(value), Some(Type::Fn(parameters, ret)) if parameters.as_slice() == std::slice::from_ref(&payload) && **ret == Type::Void)
        {
            return Err(
                "native event requires exactly void Handler(EventArgs) on the same mod".into(),
            );
        }
        let (method, is_static) = body
            .iter()
            .find_map(|decl| match &decl.kind {
                DeclKind::Method(method)
                    if method.name.text == *handler && method.params.len() == 1 =>
                {
                    Some((method, decl.has(Modifier::Static)))
                }
                _ => None,
            })
            .ok_or("native event handler declaration was not found")?;
        if !is_static && state_type.is_none() {
            return Err("native instance event requires registration-owned state".into());
        }
        if let Some(previous) = self.handlers.get(handler)
            && previous.rust_type != event.rust_type
        {
            return Err("native handler cannot subscribe to different payload types".into());
        }
        self.subscriptions
            .push(Subscription::new(&event, method, state_type, is_static)?);
        self.handlers.insert(handler.clone(), event);
        Ok(())
    }

    pub(super) fn handler(&self, name: &str) -> Option<&NativeEvent> {
        self.handlers.get(name)
    }

    pub(super) fn finish(self) -> Vec<Subscription> {
        self.subscriptions
    }
}

/// A stable local name for a projected event field, distinct from authored
/// variable names and independent of the handler parameter's spelling.
pub(super) fn field_symbol(field: &NativeEventField) -> Result<String> {
    emit::ident("_event_field", &field.rust_name)
}

pub(super) fn projected_parameters(event: &NativeEvent) -> Result<Vec<String>> {
    projected_fields(event)
        .map(|field| {
            let ty = projection_type(field)?;
            Ok(format!("{}: {ty}", field_symbol(field)?))
        })
        .collect()
}

fn projected_fields(event: &NativeEvent) -> impl Iterator<Item = &NativeEventField> {
    event
        .fields
        .iter()
        .filter(|field| projection_type(field).is_ok())
}

/// Text is borrowed from the decoded SDK payload, not copied or retained.
pub(super) fn projection_type(field: &NativeEventField) -> Result<&'static str> {
    if field.borrow_text && field.ty == Type::String {
        Ok("&str")
    } else if field.ty == Type::Yog("BlockPos".into()) {
        Ok("::yog_api::BlockPos")
    } else {
        emit::local_scalar(&field.ty)
    }
}
