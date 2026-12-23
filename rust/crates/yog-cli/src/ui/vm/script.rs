//! A Yog Script screen's typed JVM binding batch and its native view adapter.
//!
//! The VM lives in the script host. Rust receives one snapshot of all bound
//! properties, and sends one message for a command or a two-way text edit.

use std::fmt::Write as _;

use super::binding::{Binding, Mode, parse_binding};
use super::expr::{Ex, Head, VM};
use super::target::{Target, target};
use crate::ui::yui::{Element, err};
use yog_data::Diagnostic;
use yog_ids::{yui_attr as at, yui_vm as v};

pub(crate) const LANGUAGE: &str = "x:Language";
pub(crate) const YOG_SCRIPT: &str = "YogScript";
pub(crate) const RUST: &str = "Rust";
const PROXY: &str = "ScriptViewModel";

/// The two generated sources from a single authored view.
pub(crate) struct GeneratedScript {
    pub(crate) rust: String,
    pub(crate) script: String,
    pub(crate) warnings: Vec<Diagnostic>,
}

#[derive(Default)]
struct Bridge {
    properties: Vec<(&'static str, &'static str, String)>,
    events: Vec<Event>,
}

struct Event {
    statement: String,
    takes_text: bool,
}

impl Bridge {
    fn rewrite(&mut self, el: &mut Element) -> Result<(), Diagnostic> {
        let context = Element {
            name: el.name.clone(),
            line: el.line,
            attrs: Vec::new(),
            children: Vec::new(),
        };
        for (key, value) in &mut el.attrs {
            if let Some(binding) = parse_binding(value) {
                let binding = binding.map_err(|d| d.at_line(context.line))?;
                *value = self.binding(&context, key, &binding)?;
            }
        }
        for child in &mut el.children {
            self.rewrite(child)?;
        }
        Ok(())
    }

    fn binding(
        &mut self,
        el: &Element,
        key: &str,
        binding: &Binding,
    ) -> Result<String, Diagnostic> {
        let expr = binding.expr().ok_or("expected a Yog Script expression")?;
        let expression = script_expr(expr)?;
        if binding.fallback.is_some() {
            return err(el, "Yog Script binding Fallback is not supported yet");
        }
        if key == v::COMMAND {
            return self.command(el, binding, expression);
        }
        let kind = if el.name == yog_ids::yui::TOGGLE_BUTTON {
            yog_ids::yui::BUTTON
        } else {
            &el.name
        };
        let (rust, script) = match target(kind, key) {
            Some(Target::Text | Target::TextBox | Target::Placeholder | Target::Tooltip) => {
                ("String", "string")
            }
            Some(Target::Enabled | Target::Visible | Target::Checked) => ("bool", "bool"),
            _ => {
                return err(
                    el,
                    format!("{key}: this Yog Script binding target is not supported yet"),
                );
            }
        };
        let index = self.properties.len();
        self.properties.push((rust, script, expression.clone()));
        if binding.mode == Mode::TwoWay || binding.bind_back.is_some() {
            let event = self.text_event(el, key, binding, expression)?;
            return Ok(format!(
                "{{x:Bind binding_{index}, Mode=TwoWay, BindBack=set_{event}}}"
            ));
        }
        Ok(format!("{{x:Bind binding_{index}}}"))
    }

    fn command(
        &mut self,
        el: &Element,
        binding: &Binding,
        expression: String,
    ) -> Result<String, Diagnostic> {
        if binding.mode == Mode::TwoWay || binding.bind_back.is_some() {
            return err(el, "a command cannot be TwoWay");
        }
        let index = self.events.len() + 1;
        self.events.push(Event {
            statement: format!("{expression};"),
            takes_text: false,
        });
        Ok(format!("{{x:Bind dispatch_{index}()}}"))
    }

    fn text_event(
        &mut self,
        el: &Element,
        key: &str,
        binding: &Binding,
        expression: String,
    ) -> Result<usize, Diagnostic> {
        if key != at::TEXT || el.name != yog_ids::yui::TEXT_BOX {
            return err(el, "TwoWay Yog Script bindings require TextBox.text");
        }
        let index = self.events.len() + 1;
        let statement = match &binding.bind_back {
            Some(method) => format!("vm.{method}(text);"),
            None if binding.expr().is_some_and(Ex::is_place) => format!("{expression} = text;"),
            None => return err(el, "TwoWay needs an assignable property or BindBack"),
        };
        self.events.push(Event {
            statement,
            takes_text: true,
        });
        Ok(index)
    }

    fn rust_source(&self, id: &str, service: &str) -> String {
        let mut out = String::new();
        out.push_str("#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptSnapshot {\n    present: bool,\n");
        for (index, (rust, _, _)) in self.properties.iter().enumerate() {
            let _ = writeln!(out, "    binding_{index}: {rust},");
        }
        out.push_str("}\n#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptRequest { operation: i32, text: String }\n\n");
        out.push_str(
            "#[derive(Default)]\npub(super) struct ScriptViewModel;\nimpl ::yog_kit::ViewModel for ScriptViewModel {}\nimpl ScriptViewModel {\n",
        );
        let _ = writeln!(
            out,
            "    fn invoke(&self, operation: i32, text: String) -> Option<ScriptSnapshot> {{\n        ::yog_api::call_export({id:?}, {service:?}, &ScriptRequest {{ operation, text }})\n    }}"
        );
        for (i, event) in self.events.iter().enumerate() {
            let index = i + 1;
            // Each event is generated from a typed command or text assignment.
            if event.takes_text {
                let _ = writeln!(
                    out,
                    "    fn set_{index}(&mut self, text: String) {{ let _ = self.invoke({index}, text); }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    fn dispatch_{index}(&mut self) {{ let _ = self.invoke({index}, String::new()); }}"
                );
            }
        }
        out.push_str("}\n\n");
        out
    }

    fn script_source(&self, module: &str, address: &str, host: &str) -> String {
        let mut out = format!(
            "// Generated by yog build. Do not edit.\nusing Yog.Native;\nmod {module} {{\n"
        );
        let fields = self
            .properties
            .iter()
            .enumerate()
            .map(|(i, (_, script, _))| format!(", {script} Binding{i}"))
            .collect::<String>();
        let _ = writeln!(
            out,
            "    public record Snapshot(bool Present{fields});\n    [Provide({address:?})]\n    private static Snapshot Bindings(i32 operation, string text) {{\n        let mut vm = {host}.Model;"
        );
        for (index, event) in self.events.iter().enumerate() {
            let _ = writeln!(
                out,
                "        if (operation == {}) {{ {} }}",
                index + 1,
                event.statement
            );
        }
        let args = self
            .properties
            .iter()
            .map(|(_, _, expr)| format!(", {expr}"))
            .collect::<String>();
        let _ = writeln!(out, "        return new Snapshot(true{args});\n    }}\n}}");
        out
    }
}

/// A valid project path is encoded without collisions into a generated name.
pub(crate) fn module_name(name: &str) -> String {
    let mut result = String::from("GeneratedYui");
    for byte in name.bytes() {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

pub(crate) fn generate(
    root: &Element,
    name: &str,
    mod_id: Option<&str>,
) -> Result<GeneratedScript, Diagnostic> {
    if root.name != yog_ids::yui::SCREEN {
        return err(root, "Yog Script MVVM requires a Screen root");
    }
    let Some(id) = mod_id else {
        return err(root, "Yog Script screens require a mod id");
    };
    let vm = root
        .attr(at::X_VIEW_MODEL)
        .filter(|v| !v.trim().is_empty())
        .ok_or("Yog Script screens require x:ViewModel")?;
    let create = root
        .attr(at::X_CREATE)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("new {vm}()"));
    let module = module_name(name);
    let service = format!("yui/{}/bindings", module.to_ascii_lowercase());
    let mut rewritten = root.clone();
    rewritten
        .attrs
        .retain(|(key, _)| !matches!(key.as_str(), LANGUAGE | at::X_VIEW_MODEL | at::X_CREATE));
    let mut bridge = Bridge::default();
    bridge.rewrite(&mut rewritten)?;
    rewritten
        .attrs
        .push((at::X_VIEW_MODEL.into(), PROXY.into()));
    let prefix = "        let Some(snapshot) = vm.invoke(0, String::new()) else { return };\n        if !snapshot.present { return }\n        let vm = &snapshot;\n        let _ = vm;\n";
    let (mut rust, warnings) = super::generate_impl(&rewritten, name, Some(id), prefix)?;
    rust.push_str(&bridge.rust_source(id, &service));
    let export = module.to_ascii_lowercase();
    let _ = writeln!(
        rust,
        "#[::yog_api::yog_export]\npub fn {export}_open() -> bool {{ open(); true }}\n#[::yog_api::yog_export]\npub fn {export}_close() -> bool {{ close(); true }}"
    );
    let host = format!("{}ViewHost", yog_codegen::pascal(name));
    let mut script = bridge.script_source(&module, &format!("{id}:{service}"), &host);
    let _ = writeln!(
        script,
        "public static class {host} {{\n    public static readonly {vm} Model = {create};\n    [Service({:?})]\n    public static extern bool Open();\n    [Service({:?})]\n    public static extern bool Close();\n}}",
        format!("{id}:{export}_open"),
        format!("{id}:{export}_close")
    );
    Ok(GeneratedScript {
        rust,
        script,
        warnings,
    })
}

fn script_args(args: &Option<Vec<Ex>>) -> Result<String, Diagnostic> {
    args.as_ref().map_or_else(
        || Ok(String::new()),
        |args| {
            let parts = args
                .iter()
                .map(script_expr)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("({})", parts.join(", ")))
        },
    )
}

fn script_expr(expr: &Ex) -> Result<String, Diagnostic> {
    Ok(match expr {
        Ex::Not(inner) => format!("!{}", script_expr(inner)?),
        Ex::Cmp(left, operator, right) => {
            format!("{} {operator} {}", script_expr(left)?, script_expr(right)?)
        }
        Ex::Post(head, segments) => {
            let mut out = match head {
                Head::Lit(literal) => literal.clone(),
                Head::Paren(inner) => format!("({})", script_expr(inner)?),
                Head::Type(..) => {
                    return Err("use Yog Script member expressions, not Rust type paths".into());
                }
                Head::Ident(name, args) if name == VM => format!("{name}{}", script_args(args)?),
                Head::Ident(name, args) => format!("vm.{name}{}", script_args(args)?),
            };
            for segment in segments {
                let sep = if segment.opt { "?." } else { "." };
                let _ = write!(out, "{sep}{}{}", segment.name, script_args(&segment.args)?);
            }
            out
        }
    })
}

#[cfg(test)]
mod tests;
