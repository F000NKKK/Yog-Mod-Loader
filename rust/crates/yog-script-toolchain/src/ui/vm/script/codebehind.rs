//! Checked authored code-behind event names. The generated bridge keeps
//! widget and bus conventions identical to ordinary typed bindings.
use super::{Bridge, Event, EventInput, Property, expression::script_expr};
use crate::ui::vm::{binding::parse_binding, expr::Scope};
use crate::ui::yui::{Element, err};
use yog_data::Diagnostic;
use yog_ids::{yui as y, yui_attr as at, yui_vm as v};

pub(super) fn valid_type_name(name: &str) -> bool {
    name.split('.').all(valid_identifier)
}

fn valid_identifier(name: &str) -> bool {
    yog_script_analyze::rename_identifier(name).as_deref() == Some(name)
}

#[derive(Default)]
pub(super) struct Handlers {
    click: Option<String>,
    change: Option<String>,
}

impl Handlers {
    pub(super) fn read(el: &Element) -> Result<Self, Diagnostic> {
        let click = Self::name(el, at::ON_CLICK)?;
        let change = Self::name(el, at::ON_CHANGE)?;
        let submit = Self::name(el, at::ON_SUBMIT)?;
        if click.is_some()
            && (!matches!(el.name.as_str(), y::BUTTON | y::TOGGLE_BUTTON)
                || el.attr(v::COMMAND).is_some()
                || el.attr(v::COMMAND_PARAMETER).is_some())
        {
            return err(
                el,
                "on_click requires a Button/ToggleButton without a command or command_parameter",
            );
        }
        if change.is_some() && el.name != y::TEXT_BOX {
            return err(el, "on_change requires a TextBox with a text binding");
        }
        if submit.is_some()
            && (el.name != y::TEXT_BOX
                || el.attr(v::COMMAND).is_some()
                || el.attr(v::COMMAND_PARAMETER).is_some())
        {
            return err(
                el,
                "on_submit requires a TextBox without a command or command_parameter",
            );
        }
        Ok(Self { click, change })
    }

    pub(super) fn name(el: &Element, attr: &str) -> Result<Option<String>, Diagnostic> {
        let Some(name) = el.attr(attr).map(str::trim) else {
            return Ok(None);
        };
        if !valid_identifier(name) {
            return err(el, format!("{attr} must name a code-behind method"));
        }
        Ok(Some(name.to_owned()))
    }

    pub(super) fn consumes(&self, attr: &str) -> bool {
        (self.click.is_some() && attr == at::ON_CLICK)
            || (self.change.is_some() && matches!(attr, at::ON_CHANGE | at::TEXT))
            || attr == at::ON_SUBMIT
    }

    pub(super) fn rewrite(self, bridge: &mut Bridge, el: &mut Element) -> Result<(), Diagnostic> {
        if let Some(method) = self.click {
            bridge.has_code_behind_handler = true;
            let event = bridge.events.len() + 1;
            bridge.events.push(Event {
                statement: format!("view.{method}();"),
                input: EventInput::Empty,
            });
            el.attrs.retain(|(key, _)| key != at::ON_CLICK);
            el.attrs
                .push((v::COMMAND.into(), format!("{{x:Bind dispatch_{event}()}}")));
        }
        if let Some(method) = self.change {
            bridge.has_code_behind_handler = true;
            let binding = el
                .attr(at::TEXT)
                .and_then(parse_binding)
                .transpose()?
                .ok_or_else(|| {
                    Diagnostic::from("on_change needs a bound TextBox.text").at_line(el.line)
                })?;
            if binding.bind_back.is_some() || binding.fallback.is_some() {
                return err(el, "on_change cannot be combined with BindBack or Fallback");
            }
            let expression = script_expr(
                binding.expr().ok_or("on_change needs a text expression")?,
                Scope::Screen,
            )?;
            let property = bridge.properties.len();
            bridge
                .properties
                .push(Property::new("String", "string", expression));
            let event = bridge.events.len() + 1;
            bridge.events.push(Event {
                statement: format!("view.{method}(text);"),
                input: EventInput::Text,
            });
            el.attrs
                .retain(|(key, _)| !matches!(key.as_str(), at::TEXT | at::ON_CHANGE));
            el.attrs.push((
                at::TEXT.into(),
                format!("{{x:Bind binding_{property}, Mode=TwoWay, BindBack=set_{event}}}"),
            ));
        }
        Ok(())
    }
}

/// Assign submit operations after existing bindings and commands so adding
/// keyboard submission never renumbers an existing screen's frame operations.
pub(super) fn rewrite_submits(bridge: &mut Bridge, el: &mut Element) -> Result<(), Diagnostic> {
    if super::list::is_list(&el.name) {
        return Ok(());
    }
    if let Some(method) = Handlers::name(el, at::ON_SUBMIT)? {
        bridge.has_code_behind_handler = true;
        let event = bridge.events.len() + 1;
        bridge.events.push(Event {
            statement: format!("view.{method}(text);"),
            input: EventInput::Submit,
        });
        el.attrs.retain(|(key, _)| key != at::ON_SUBMIT);
        el.attrs
            .push((v::COMMAND.into(), format!("{{x:Bind submit_{event}()}}")));
    }
    for child in &mut el.children {
        rewrite_submits(bridge, child)?;
    }
    Ok(())
}
