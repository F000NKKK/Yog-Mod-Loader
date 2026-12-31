//! Typed ICommand projection for screen and keyed row bindings. A parameter
//! stays on the script host and is evaluated once for each dispatch; the
//! native request continues to carry only its operation and optional row key.

use super::expression::script_expr;
use crate::ui::{
    vm::{
        binding::{Binding, Mode, parse_binding},
        expr::{Ex, Scope},
    },
    yui::{Element, err},
};
use yog_data::Diagnostic;
use yog_ids::{yui_attr as at, yui_vm as v};

pub(super) struct ObjectCommand {
    expression: String,
    enabled: String,
    parameter: Option<String>,
}

impl ObjectCommand {
    pub(super) fn read(el: &Element, scope: Scope) -> Result<Option<Self>, Diagnostic> {
        let binding = el
            .attr(v::COMMAND)
            .and_then(parse_binding)
            .transpose()
            .map_err(|d| d.at_line(el.line))?;
        let command = binding.filter(|binding| binding.expr().is_some_and(Ex::is_place));
        let parameter = el.attr(v::COMMAND_PARAMETER);
        let Some(command) = command else {
            if parameter.is_some() {
                return err(
                    el,
                    "command_parameter requires an ICommand property binding, not a method call",
                );
            }
            return Ok(None);
        };
        let command_expression = expression(el, &command, scope)?;
        let enabled = Self::enabled(el, scope)?;
        let parameter = parameter
            .map(|value| {
                let binding = parse_binding(value)
                    .ok_or("command_parameter needs a one-way {x:Bind ...}")?
                    .map_err(|d| d.at_line(el.line))?;
                expression(el, &binding, scope)
            })
            .transpose()?
            .filter(|value| value != "null");
        Ok(Some(Self {
            expression: command_expression,
            enabled,
            parameter,
        }))
    }

    fn enabled(el: &Element, scope: Scope) -> Result<String, Diagnostic> {
        let Some(value) = el.attr(at::ENABLED) else {
            return Ok("true".into());
        };
        if let Some(binding) = parse_binding(value) {
            expression(el, &binding.map_err(|d| d.at_line(el.line))?, scope)
        } else if matches!(value, "true" | "false") {
            Ok(value.into())
        } else {
            err(el, "ICommand enabled requires a boolean or binding")
        }
    }

    pub(super) fn consumes(key: &str) -> bool {
        matches!(key, v::COMMAND | v::COMMAND_PARAMETER | at::ENABLED)
    }

    pub(super) fn availability(&self) -> String {
        let parameter = self.parameter.as_deref().unwrap_or("null");
        format!(
            "({}) && {}.CanExecute({parameter})",
            self.enabled, self.expression
        )
    }

    /// Recheck the enabled binding before resolving either the command or its
    /// parameter. An event queued while enabled must not evaluate getters
    /// after the control becomes disabled. Keep the same checked command and
    /// parameter for CanExecute and Execute.
    pub(super) fn dispatch(&self) -> String {
        let command = &self.expression;
        let enabled = &self.enabled;
        match &self.parameter {
            Some(parameter) => format!(
                "if ({enabled}) {{ System.Input.ICommand command = {command}; let parameter = {parameter}; if (command.CanExecute(parameter)) {{ command.Execute(parameter); }} }}"
            ),
            None => format!(
                "if ({enabled}) {{ System.Input.ICommand command = {command}; if (command.CanExecute(null)) {{ command.Execute(null); }} }}"
            ),
        }
    }

    pub(super) fn rewrite(self, el: &mut Element, property: usize, event: String) {
        el.attrs.retain(|(key, _)| !Self::consumes(key));
        el.attrs
            .push((at::ENABLED.into(), format!("{{x:Bind binding_{property}}}")));
        el.attrs
            .push((v::COMMAND.into(), format!("{{x:Bind {event}}}")));
    }
}

fn expression(el: &Element, binding: &Binding, scope: Scope) -> Result<String, Diagnostic> {
    if binding.mode != Mode::OneWay || binding.bind_back.is_some() || binding.fallback.is_some() {
        return err(
            el,
            "ICommand, command_parameter and enabled require one-way bindings without Fallback or BindBack",
        );
    }
    script_expr(
        binding
            .expr()
            .ok_or("expected an ICommand binding expression")?,
        scope,
    )
    .map_err(|d| d.at_line(el.line))
}
