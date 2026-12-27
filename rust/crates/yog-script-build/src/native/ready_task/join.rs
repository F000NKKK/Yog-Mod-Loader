//! Exact checked task combinations. The result representation is selected
//! by the checked bundled overload, rather than a spelling or a cast.

mod values;

use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::{
    members::{WHEN_ALL, WHEN_ANY},
    system::TASK,
};

use super::{ReadyBody, Result, emit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Materialized {
    Void,
    Value,
    Array,
    Nested,
}

struct Plan<'a> {
    item: Option<&'a Type>,
    kind: Materialized,
}

impl<'a> Plan<'a> {
    fn resolve(body: &'a ReadyBody<'_>, value: &Expr, name: &str) -> Result<Self> {
        let method = body
            .types
            .method(value)
            .ok_or("native task combination requires a resolved overload")?;
        if !body.runtime_linked
            || !body.types.library_tasks()
            || method.owner.as_deref() != Some(TASK)
            || method.owner_arity != 0
            || method.name != name
            || method.extension
            || method.rest_from != Some(0)
        {
            return Err("native task combination requires the bundled params overload".into());
        }
        let item = match (method.generics, method.type_args.as_slice()) {
            (0, []) => None,
            (1, [item]) => {
                body.value_type(item)?;
                Some(item)
            }
            _ => return Err("native task combination requires a copy-valued or void task".into()),
        };
        let input = Type::Own(TASK.to_owned(), item.into_iter().cloned().collect());
        if method.rest_item.as_ref() != Some(&input) {
            return Err("native task combination requires the exact checked params item".into());
        }
        let (kind, result) = match (name, item) {
            (WHEN_ALL, None) => (Materialized::Void, input),
            (WHEN_ALL, Some(item)) => (
                Materialized::Array,
                Type::Own(
                    TASK.to_owned(),
                    vec![Type::Array(Box::new(item.clone()), 1)],
                ),
            ),
            (WHEN_ANY, _) => (
                Materialized::Nested,
                Type::Own(TASK.to_owned(), vec![input]),
            ),
            _ => return Err("unsupported native task combination".into()),
        };
        if body.checked(value)? != &result {
            return Err("native task combination requires the exact checked result".into());
        }
        Ok(Self { item, kind })
    }

    fn task_type(&self, body: &ReadyBody<'_>) -> Result<String> {
        self.item
            .map_or_else(|| Ok("()".into()), |item| body.value_type(item))
    }

    fn render(&self, body: &ReadyBody<'_>, args: &[Arg]) -> Result<String> {
        let expected = Type::Own(TASK.to_owned(), self.item.into_iter().cloned().collect());
        for arg in args {
            if arg.name.is_some() || arg.pass.is_some() || body.checked(&arg.value)? != &expected {
                return Err(
                    "native task combination requires exact positional task arguments".into(),
                );
            }
        }
        if self.kind == Materialized::Array {
            // Ready-only copy-valued inputs need no individual Arc or join state.
            let ready = args
                .iter()
                .map(|arg| body.ready_join_value(&arg.value))
                .collect::<Result<Vec<_>>>()?;
            if ready.iter().all(Option::is_some) {
                let ready = ready.into_iter().flatten().collect::<Vec<_>>().join(", ");
                return Ok(format!(
                    "::yog_script_runtime::Task::from_result(::std::vec::Vec::<{}>::from([{ready}]))",
                    self.task_type(body)?
                ));
            }
        }
        let kind = if self.item.is_some() {
            Materialized::Value
        } else {
            Materialized::Void
        };
        let inputs = args
            .iter()
            .map(|arg| body.task_argument(&arg.value, kind))
            .collect::<Result<Vec<_>>>()?;
        let function = match self.kind {
            Materialized::Void => "when_all_void",
            Materialized::Array => "when_all_values",
            Materialized::Nested => "when_any",
            Materialized::Value => unreachable!("a combination never returns a scalar task"),
        };
        let owner = if self.kind == Materialized::Void {
            "::yog_script_runtime::Task".to_owned()
        } else {
            format!("::yog_script_runtime::Task::<{}>", self.task_type(body)?)
        };
        Ok(format!("{owner}::{function}(&[{}])", inputs.join(", ")))
    }
}

impl ReadyBody<'_> {
    pub(super) fn joined_task(&self, value: &Expr) -> Result<Option<(String, Materialized)>> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Ok(None);
        };
        let callee = match &callee.kind {
            ExprKind::TypeArgs { expr, .. } => expr.as_ref(),
            _ => callee.as_ref(),
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Ok(None);
        };
        if !matches!(name.text.as_str(), WHEN_ALL | WHEN_ANY)
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == TASK)
            || self.types.is_local(expr)
        {
            return Ok(None);
        }
        let plan = Plan::resolve(self, value, &name.text)?;
        Ok(Some((plan.render(self, args)?, plan.kind)))
    }

    fn ready_join_value(&self, value: &Expr) -> Result<Option<String>> {
        if let ExprKind::Ident(name) = &value.kind
            && self.tasks.contains(name)
            && self.types.is_local(value)
        {
            return Ok(Some(format!("{}.result()", emit::ident("v", name)?)));
        }
        let Some(method) = self.types.method(value) else {
            return Ok(None);
        };
        if method.owner.as_deref() == Some(TASK)
            && method.name == yog_script_ids::members::FROM_RESULT
        {
            return Ok(Some(format!("({}).result()", self.construct_ready(value)?)));
        }
        Ok(None)
    }

    pub(super) fn task_argument(&self, value: &Expr, expected: Materialized) -> Result<String> {
        if let Some((rendered, kind)) = self.materialized_task(value)? {
            if kind != expected {
                return Err(
                    "native task argument requires the exact copy-valued or void handle".into(),
                );
            }
            return Ok(if matches!(value.kind, ExprKind::Ident(_)) {
                format!("{rendered}.clone()")
            } else {
                rendered
            });
        }
        if expected == Materialized::Value
            && let Some(ready) = self.ready_join_value(value)?
        {
            return Ok(format!("::yog_script_runtime::Task::from_result({ready})"));
        }
        Err("native task argument requires a materialized or proven ready handle".into())
    }
}
