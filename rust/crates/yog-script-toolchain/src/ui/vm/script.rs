//! A Yog Script screen's typed JVM binding batch and its native view adapter.
//!
//! The VM lives in the script host. Rust receives one snapshot of all bound
//! properties, and sends one message for a command or a two-way text edit.

use std::fmt::Write as _;

use super::binding::{Binding, Mode, parse_binding};
use super::expr::{Ex, Scope};
use super::target::{Target, target};
use crate::ui::yui::{Element, err};
use yog_data::Diagnostic;
use yog_ids::{yui_attr as at, yui_vm as v};

mod codebehind;
mod command;
mod expression;
mod lifecycle;
mod list;
use codebehind::Handlers;
use command::ObjectCommand;
use expression::script_expr;
use lifecycle::Lifecycle;
use list::ListProjection;

pub(crate) const LANGUAGE: &str = "x:Language";
pub(crate) const YOG_SCRIPT: &str = "YogScript";
pub(crate) const RUST: &str = "Rust";
const PROXY: &str = "ScriptViewModel";

/// Exactly the same root selection is used by code generation and by the
/// script-only mod's native adapter registration.
pub(crate) fn selected(root: &Element) -> Result<bool, Diagnostic> {
    let has_class = root.attr(at::X_CLASS).is_some();
    let language = root
        .attr(LANGUAGE)
        .unwrap_or(if has_class { YOG_SCRIPT } else { RUST });
    let selected = match language {
        RUST => false,
        YOG_SCRIPT => true,
        other => {
            return err(
                root,
                format!("unknown x:Language {other:?}; use Rust or YogScript"),
            );
        }
    };
    if has_class && (!selected || root.name != yog_ids::yui::SCREEN) {
        return err(root, "x:Class requires a Yog Script Screen");
    }
    if root.attr(at::X_REGISTRATION).is_some() {
        if !selected || root.name != yog_ids::yui::SCREEN {
            return err(root, "x:Registration requires a Yog Script Screen");
        }
        automatic_registration(root)?;
    }
    lifecycle::validate(root, selected && has_class)?;
    Ok(selected)
}

/// The generated mod root owns Script-backed Screen adapters by default.
/// Manual views still have both generated artifacts, but their authored
/// registrar chooses whether and when to register the native adapter.
pub(crate) fn automatic_registration(root: &Element) -> Result<bool, Diagnostic> {
    match root.attr(at::X_REGISTRATION) {
        None | Some(v::REGISTRATION_AUTOMATIC) => Ok(true),
        Some(v::REGISTRATION_MANUAL) => Ok(false),
        Some(other) => err(
            root,
            format!("unknown x:Registration {other:?}; use Automatic or Manual"),
        ),
    }
}

/// The two generated sources from a single authored view.
pub(crate) struct GeneratedScript {
    pub(crate) rust: String,
    pub(crate) script: String,
    pub(crate) warnings: Vec<Diagnostic>,
}

#[derive(Default)]
struct Bridge {
    module: String,
    code_behind: bool,
    has_code_behind_handler: bool,
    properties: Vec<Property>,
    events: Vec<Event>,
    lists: Vec<ListProjection>,
    lifecycle: Lifecycle,
}

struct Property {
    rust: String,
    script: String,
    expression: String,
}

impl Property {
    fn new(rust: impl Into<String>, script: impl Into<String>, expression: String) -> Self {
        Self {
            rust: rust.into(),
            script: script.into(),
            expression,
        }
    }
}

struct Event {
    statement: String,
    input: EventInput,
}

#[derive(Clone, Copy)]
enum EventInput {
    Empty,
    Text,
    Submit,
    Row(usize),
    Lifecycle,
}

impl Bridge {
    fn rewrite(&mut self, el: &mut Element) -> Result<(), Diagnostic> {
        if list::is_list(&el.name) {
            return self.rewrite_list(el);
        }
        self.rewrite_attributes(el)?;
        for child in &mut el.children {
            self.rewrite(child)?;
        }
        Ok(())
    }

    fn rewrite_attributes(&mut self, el: &mut Element) -> Result<(), Diagnostic> {
        let context = Element {
            name: el.name.clone(),
            line: el.line,
            attrs: Vec::new(),
            children: Vec::new(),
        };
        let handlers = if self.code_behind {
            Handlers::read(el)?
        } else {
            Handlers::default()
        };
        let object_command = ObjectCommand::read(el, Scope::Screen)?;
        for (key, value) in &mut el.attrs {
            if handlers.consumes(key) || (object_command.is_some() && ObjectCommand::consumes(key))
            {
                continue;
            }
            if let Some(binding) = parse_binding(value) {
                let binding = binding.map_err(|d| d.at_line(context.line))?;
                *value = self.binding(&context, key, &binding)?;
            }
        }
        if let Some(command) = object_command {
            let property = self.properties.len();
            self.properties
                .push(Property::new("bool", "bool", command.availability()));
            let event = self.events.len() + 1;
            self.events.push(Event {
                statement: command.dispatch(),
                input: EventInput::Empty,
            });
            command.rewrite(el, property, format!("dispatch_{event}()"));
        }
        handlers.rewrite(self, el)?;
        Ok(())
    }

    fn binding(
        &mut self,
        el: &Element,
        key: &str,
        binding: &Binding,
    ) -> Result<String, Diagnostic> {
        let expr = binding.expr().ok_or("expected a Yog Script expression")?;
        let expression = script_expr(expr, Scope::Screen)?;
        if binding.fallback.is_some() {
            return err(el, "Yog Script binding Fallback is not supported yet");
        }
        if key == v::COMMAND {
            return self.command(el, binding, expression);
        }
        let (rust, script) = target_types(el, key)?;
        let index = self.properties.len();
        self.properties
            .push(Property::new(rust, script, expression.clone()));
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
            input: EventInput::Empty,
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
            input: EventInput::Text,
        });
        Ok(index)
    }

    fn action_lists(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.lists.len()).filter(|list| {
            self.events
                .iter()
                .any(|event| matches!(event.input, EventInput::Row(n) if n == *list))
        })
    }

    fn update_prefix(&self) -> String {
        let mut out = String::from(
            "        let Some(snapshot) = vm.invoke(0, String::new()) else { return };\n        if !snapshot.present { return }\n",
        );
        for list in self.action_lists() {
            let property = self.lists[list].property_index();
            let _ = writeln!(
                out,
                "        vm.list_keys_{list}.replace(snapshot.binding_{property}.iter().map(|row| row.key.clone()).collect());"
            );
        }
        out.push_str("        let vm = &snapshot;\n        let _ = vm;\n");
        out
    }

    fn rust_source(&self, id: &str, service: &str) -> String {
        let mut out = String::new();
        out.push_str("#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptSnapshot {\n    present: bool,\n");
        for (index, property) in self.properties.iter().enumerate() {
            let _ = writeln!(out, "    binding_{index}: {},", property.rust);
        }
        out.push_str("}\n#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptRequest { operation: i32, text: String }\n\n");
        self.rust_proxy(&mut out, id, service);
        for list in &self.lists {
            out.push_str(&list.rust_source());
        }
        if self.lists.iter().any(|list| list.has_selection()) {
            out.push_str(list::RUST_SELECTION);
        }
        out
    }

    fn rust_proxy(&self, out: &mut String, id: &str, service: &str) {
        out.push_str("#[derive(Default)]\npub(super) struct ScriptViewModel");
        if self
            .events
            .iter()
            .any(|e| matches!(e.input, EventInput::Row(_)))
        {
            out.push_str(" {\n");
            for list in self.action_lists() {
                let _ = writeln!(
                    out,
                    "    list_keys_{list}: ::std::cell::RefCell<Vec<String>>,"
                );
            }
            out.push_str("}\n");
        } else {
            out.push_str(";\n");
        }
        self.lifecycle.rust_impl(out);
        out.push_str("impl ScriptViewModel {\n");
        let _ = writeln!(
            out,
            "    fn invoke(&self, operation: i32, text: String) -> Option<ScriptSnapshot> {{\n        ::yog_api::call_export({id:?}, {service:?}, &ScriptRequest {{ operation, text }})\n    }}"
        );
        for (i, event) in self.events.iter().enumerate() {
            let index = i + 1;
            // Each event is generated from a typed command or text assignment.
            match event.input {
                EventInput::Submit => {
                    let _ = writeln!(
                        out,
                        "    fn submit_{index}(&mut self, text: String) {{ let _ = self.invoke({index}, text); }}"
                    );
                }
                EventInput::Text => {
                    let _ = writeln!(
                        out,
                        "    fn set_{index}(&mut self, text: String) {{ let _ = self.invoke({index}, text); }}"
                    );
                }
                EventInput::Lifecycle => {}
                EventInput::Empty => {
                    let _ = writeln!(
                        out,
                        "    fn dispatch_{index}(&mut self) {{ let _ = self.invoke({index}, String::new()); }}"
                    );
                }
                EventInput::Row(list) => {
                    let _ = writeln!(
                        out,
                        "    fn dispatch_list_{index}(&mut self, index: u32) {{\n        let keys = self.list_keys_{list}.borrow();\n        let Some(key) = keys.get(index as usize) else {{ return }};\n        if keys.iter().filter(|candidate| *candidate == key).count() != 1 {{ return }}\n        let _ = self.invoke({index}, key.clone());\n    }}"
                    );
                }
            }
        }
        out.push_str("}\n\n");
    }

    fn script_source(&self, module: &str, address: &str, host: &str, vm: &str) -> String {
        let mut out = String::from(
            "// Generated by yog build. Do not edit.\nusing Yog.Native;\nusing System.Collections.Generic;\n",
        );
        for list in &self.lists {
            out.push_str(&list.script_record());
        }
        let _ = writeln!(out, "mod {module} {{");
        for list in &self.lists {
            out.push_str(&list.script_source(vm));
        }
        if self.lists.iter().any(|list| list.has_selection()) {
            out.push_str(list::SCRIPT_SELECTION);
        }
        let fields = self
            .properties
            .iter()
            .enumerate()
            .map(|(i, p)| format!(", {} Binding{i}", p.script))
            .collect::<String>();
        let _ = writeln!(
            out,
            "    public record Snapshot(bool Present{fields});\n    [Provide({address:?})]\n    private static Snapshot Bindings(i32 operation, string text) {{\n        let mut vm = {host}.Model;"
        );
        if self.has_code_behind_handler {
            let _ = writeln!(out, "        let mut view = {host}.CodeBehind;");
        }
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
            .map(|p| format!(", {}", p.expression))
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
    let class = root.attr(at::X_CLASS).map(str::trim);
    if class.is_some_and(|name| !codebehind::valid_type_name(name)) {
        return err(root, "x:Class must name an authored Yog Script type");
    }
    let vm = root
        .attr(at::X_VIEW_MODEL)
        .map(str::trim)
        .or(class)
        .filter(|v| !v.is_empty())
        .ok_or("Yog Script screens require x:ViewModel or x:Class")?;
    let distinct = root.attr(at::X_VIEW_MODEL).is_some() && class.is_some();
    if distinct && class == Some(vm) {
        return err(
            root,
            "x:Class and x:ViewModel must name distinct types; omit x:ViewModel for direct bindings",
        );
    }
    let create = root
        .attr(at::X_CREATE)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("new {vm}()"));
    let module = module_name(name);
    let service = format!("yui/{}/bindings", module.to_ascii_lowercase());
    let mut rewritten = root.clone();
    let hooks = lifecycle::read(root)?;
    rewritten.attrs.retain(|(key, _)| {
        !matches!(
            key.as_str(),
            LANGUAGE
                | at::X_VIEW_MODEL
                | at::X_CLASS
                | at::X_CREATE
                | at::X_REGISTRATION
                | at::ON_OPEN
                | at::ON_CLOSE
        )
    });
    let mut bridge = Bridge {
        module: module.clone(),
        code_behind: class.is_some(),
        ..Bridge::default()
    };
    bridge.rewrite(&mut rewritten)?;
    if class.is_some() {
        codebehind::rewrite_submits(&mut bridge, &mut rewritten)?;
        bridge.lifecycle = hooks.append(&mut bridge);
    }
    rewritten
        .attrs
        .push((at::X_VIEW_MODEL.into(), PROXY.into()));
    let prefix = bridge.update_prefix();
    let submit_methods = bridge
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| matches!(event.input, EventInput::Submit))
        .map(|(i, _)| format!("submit_{}", i + 1))
        .collect::<Vec<_>>();
    let (mut rust, warnings) =
        super::generate_impl(&rewritten, name, Some(id), &prefix, &submit_methods)?;
    rust.push_str(&bridge.rust_source(id, &service));
    let export = module.to_ascii_lowercase();
    let _ = writeln!(
        rust,
        "#[::yog_api::yog_export]\npub fn {export}_open() -> bool {{ open(); true }}\n#[::yog_api::yog_export]\npub fn {export}_close() -> bool {{ close(); true }}"
    );
    let host = format!("{}ViewHost", yog_codegen::pascal(name));
    let mut script = bridge.script_source(&module, &format!("{id}:{service}"), &host, vm);
    let code_behind = match class {
        Some(class) if distinct => {
            format!("    public static readonly {class} CodeBehind = new {class}(Model);\n")
        }
        Some(class) => format!("    public static readonly {class} CodeBehind = Model;\n"),
        None => String::new(),
    };
    let _ = writeln!(
        script,
        "public static class {host} {{\n    public static readonly {vm} Model = {create};\n{code_behind}    [Service({:?})]\n    public static extern bool Open();\n    [Service({:?})]\n    public static extern bool Close();\n}}",
        format!("{id}:{export}_open"),
        format!("{id}:{export}_close")
    );
    Ok(GeneratedScript {
        rust,
        script,
        warnings,
    })
}

fn target_types(el: &Element, key: &str) -> Result<(&'static str, &'static str), Diagnostic> {
    let kind = if el.name == yog_ids::yui::TOGGLE_BUTTON {
        yog_ids::yui::BUTTON
    } else {
        &el.name
    };
    if crate::ui::yui::is_custom_component(kind) && !crate::ui::yui::is_common_attr(key) {
        return Ok(("String", "string"));
    }
    match target(kind, key) {
        Some(Target::Text | Target::TextBox | Target::Placeholder | Target::Tooltip) => {
            Ok(("String", "string"))
        }
        Some(Target::Enabled | Target::Visible | Target::Checked) => Ok(("bool", "bool")),
        // Snapshot values use the exact scalar accepted by the shared native
        // binding conversion: pixel dimensions, numeric style and ARGB bits.
        Some(Target::Size(_) | Target::Number(_)) => Ok(("f32", "f32")),
        Some(Target::Color(_)) => Ok(("u32", "u32")),
        _ => err(
            el,
            format!("{key}: this Yog Script binding target is not supported yet"),
        ),
    }
}

#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod tests;
