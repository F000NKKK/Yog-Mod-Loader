//! Root code-behind hooks dispatched through the ordinary typed view service.
use std::fmt::Write as _;

use super::{Bridge, Event, EventInput, codebehind::Handlers};
use crate::ui::yui::{Element, err};
use yog_data::Diagnostic;
use yog_ids::yui_attr as at;

#[derive(Default)]
pub(super) struct Lifecycle {
    open: Option<usize>,
    close: Option<usize>,
}

pub(super) struct Hooks {
    open: Option<String>,
    close: Option<String>,
}

/// Lifecycle is a root-only contract, not an arbitrary widget property.
pub(super) fn validate(root: &Element, has_code_behind: bool) -> Result<(), Diagnostic> {
    if !has_code_behind && has_hooks(root) {
        return err(
            root,
            "on_open/on_close require a Yog Script Screen with x:Class",
        );
    }
    for child in &root.children {
        reject_nested(child)?;
    }
    Ok(())
}

fn has_hooks(element: &Element) -> bool {
    element.attr(at::ON_OPEN).is_some() || element.attr(at::ON_CLOSE).is_some()
}

fn reject_nested(element: &Element) -> Result<(), Diagnostic> {
    if has_hooks(element) {
        return err(
            element,
            "on_open/on_close are only valid on the Screen root",
        );
    }
    for child in &element.children {
        reject_nested(child)?;
    }
    Ok(())
}

pub(super) fn read(root: &Element) -> Result<Hooks, Diagnostic> {
    Ok(Hooks {
        open: Handlers::name(root, at::ON_OPEN)?,
        close: Handlers::name(root, at::ON_CLOSE)?,
    })
}

impl Hooks {
    /// Append after every widget operation, including text submission.
    pub(super) fn append(self, bridge: &mut Bridge) -> Lifecycle {
        Lifecycle {
            open: append_hook(bridge, self.open),
            close: append_hook(bridge, self.close),
        }
    }
}

fn append_hook(bridge: &mut Bridge, method: Option<String>) -> Option<usize> {
    let method = method?;
    bridge.has_code_behind_handler = true;
    bridge.events.push(Event {
        statement: format!("view.{method}();"),
        input: EventInput::Lifecycle,
    });
    Some(bridge.events.len())
}

impl Lifecycle {
    pub(super) fn rust_impl(&self, out: &mut String) {
        out.push_str("impl ::yog_kit::ViewModel for ScriptViewModel {");
        for (hook, operation) in [("on_open", self.open), ("on_close", self.close)] {
            if let Some(operation) = operation {
                let _ = write!(
                    out,
                    "\n    fn {hook}(&mut self, _cx: &mut ::yog_kit::Cx<'_, Self>) {{ let _ = self.invoke({operation}, String::new()); }}\n"
                );
            }
        }
        out.push_str("}\n");
    }
}
