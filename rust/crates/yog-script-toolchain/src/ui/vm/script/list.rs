//! Project a script collection into typed row snapshots in the same bus batch.
//! Native ItemsHost still owns row identity, layout and widget instances.

use std::fmt::Write as _;

use super::{
    Bridge, Event, EventInput, Property, command::ObjectCommand, expression::script_expr,
    target_types,
};
use crate::ui::vm::binding::{Binding, Mode, parse_binding};
use crate::ui::vm::expr::Scope;
use crate::ui::yui::{Element, err};
use yog_data::Diagnostic;
use yog_ids::{yui as y, yui_attr as at, yui_vm as v};

pub(super) fn is_list(kind: &str) -> bool {
    matches!(kind, y::LIST_VIEW | y::ITEMS_CONTROL | y::CONTENT_PRESENTER)
}

pub(super) struct ListProjection {
    number: usize,
    source: String,
    row_type: String,
    key: Option<String>,
    fields: Vec<Property>,
    property_index: usize,
    selection: bool,
}

impl Bridge {
    pub(super) fn rewrite_list(&mut self, el: &mut Element) -> Result<(), Diagnostic> {
        if el.name == y::CONTENT_PRESENTER {
            return err(el, "Yog Script ContentPresenter is not supported yet");
        }
        let source = expression(el, v::ITEMS, Scope::Screen)?;
        let key = el
            .attr(v::KEY)
            .map(|_| expression(el, v::KEY, Scope::Template))
            .transpose()?;
        let selected = el
            .attr(at::SELECTED)
            .map(|value| parse_binding(value).ok_or("selected needs a binding")?)
            .transpose()?;
        let number = self.lists.len();
        el.attrs
            .retain(|(attr, _)| !matches!(attr.as_str(), v::ITEMS | v::KEY | at::SELECTED));
        self.rewrite_attributes(el)?;
        let index = self.properties.len();
        let projection = ListProjection {
            number,
            source,
            row_type: format!("{}Row{number}", self.module),
            key,
            fields: Vec::new(),
            property_index: index,
            selection: selected.is_some(),
        };
        self.properties.push(Property::new(
            format!("Vec<ScriptRow{number}>"),
            format!("List<{}>", projection.row_type),
            format!("Collect{number}(in vm)"),
        ));
        el.attrs
            .push((v::ITEMS.into(), format!("{{x:Bind binding_{index}}}")));
        if projection.key.is_some() {
            el.attrs.push((v::KEY.into(), "{x:Bind key}".into()));
        }
        if let Some(binding) = selected {
            let selected =
                projection.selection(el, &binding, &mut self.properties, &mut self.events)?;
            el.attrs.push((at::SELECTED.into(), selected));
        }
        self.lists.push(projection);
        self.rewrite_list_children(el, number)
    }

    fn rewrite_list_children(&mut self, el: &mut Element, number: usize) -> Result<(), Diagnostic> {
        let projection = &mut self.lists[number];
        let mut empty = Vec::new();
        for (index, child) in el.children.iter_mut().enumerate() {
            if child.name.ends_with(".Empty") {
                empty.push(index);
            } else {
                projection.rewrite_row(child, &mut self.events)?;
            }
        }
        for index in empty {
            self.rewrite(&mut el.children[index])?;
        }
        Ok(())
    }
}

fn expression(el: &Element, attr: &str, scope: Scope) -> Result<String, Diagnostic> {
    let binding = el
        .attr(attr)
        .and_then(parse_binding)
        .ok_or_else(|| Diagnostic::from(format!("{attr} needs a binding")).at_line(el.line))??;
    if binding.mode == Mode::TwoWay || binding.bind_back.is_some() || binding.fallback.is_some() {
        return err(el, format!("{attr} needs a one-way expression"));
    }
    script_expr(
        binding.expr().ok_or("expected a Yog Script expression")?,
        scope,
    )
}

impl ListProjection {
    pub(super) fn property_index(&self) -> usize {
        self.property_index
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selection
    }

    fn rewrite_row(&mut self, el: &mut Element, events: &mut Vec<Event>) -> Result<(), Diagnostic> {
        if is_list(&el.name) {
            return err(el, "nested Yog Script lists are not supported yet");
        }
        let context = Element {
            name: el.name.clone(),
            line: el.line,
            attrs: Vec::new(),
            children: Vec::new(),
        };
        let object_command = ObjectCommand::read(el, Scope::Template)?;
        for (key, value) in &mut el.attrs {
            if object_command.is_some() && ObjectCommand::consumes(key) {
                continue;
            }
            let Some(binding) = parse_binding(value) else {
                continue;
            };
            let binding = binding.map_err(|d| d.at_line(context.line))?;
            if binding.mode == Mode::TwoWay
                || binding.bind_back.is_some()
                || binding.fallback.is_some()
            {
                return err(
                    &context,
                    "Yog Script item templates currently support one-way bindings only",
                );
            }
            let expr = script_expr(
                binding.expr().ok_or("expected a Yog Script expression")?,
                Scope::Template,
            )?;
            if key == v::COMMAND {
                let event = self.event(&context, events, &format!("{expr};"))?;
                *value = format!("{{x:Bind vm.dispatch_list_{event}(index)}}");
                continue;
            }
            let (rust, script) = target_types(&context, key)?;
            let index = self.fields.len();
            self.fields.push(Property::new(rust, script, expr));
            *value = format!("{{x:Bind binding_{index}}}");
        }
        if let Some(command) = object_command {
            let field = self.fields.len();
            self.fields
                .push(Property::new("bool", "bool", command.availability()));
            let event = self.event(el, events, &command.dispatch())?;
            command.rewrite(el, field, format!("vm.dispatch_list_{event}(index)"));
        }
        for child in &mut el.children {
            self.rewrite_row(child, events)?;
        }
        Ok(())
    }

    fn selection(
        &self,
        el: &Element,
        binding: &Binding,
        properties: &mut Vec<Property>,
        events: &mut Vec<Event>,
    ) -> Result<String, Diagnostic> {
        if el.name != y::LIST_VIEW || self.key.is_none() {
            return err(
                el,
                "selected requires ListView with an explicit key binding",
            );
        }
        if binding.fallback.is_some() {
            return err(el, "selected does not accept Fallback");
        }
        let expr = binding.expr().ok_or("selected needs an expression")?;
        let read = script_expr(expr, Scope::Screen)?;
        let index = properties.len();
        properties.push(Property::new(
            "ScriptSelection",
            "SelectionValue",
            format!("Selection({read})"),
        ));
        let statement = if let Some(method) = &binding.bind_back {
            format!("vm.{method}(text);")
        } else if binding.mode == Mode::TwoWay {
            if !expr.is_place() {
                return err(el, "selected TwoWay needs a writable property or BindBack");
            }
            format!("{read} = text;")
        } else {
            return Ok(format!("{{x:Bind binding_{index}.selected()}}"));
        };
        let event = self.event(el, events, &statement)?;
        Ok(format!(
            "{{x:Bind binding_{index}.selected(), BindBack=dispatch_list_{event}}}"
        ))
    }

    fn event(
        &self,
        el: &Element,
        events: &mut Vec<Event>,
        statement: &str,
    ) -> Result<usize, Diagnostic> {
        let Some(key) = &self.key else {
            return err(el, "item commands require an explicit stable key binding");
        };
        if key == "index" {
            return err(
                el,
                "item commands need a stable model key, not the row index",
            );
        }
        let source = &self.source;
        let index = events.len() + 1;
        // The native view sends the key that was rendered, not a possibly
        // stale index. Re-resolve on the JVM and reject absent/duplicate keys.
        let statement = format!(
            "let mut matched = -1; let mut duplicate = false; let mut index = 0; foreach (let item in {source}) {{ if (({key}).ToString() == text) {{ if (matched >= 0) duplicate = true; matched = index; }} index += 1; }} if (!duplicate && matched >= 0) {{ index = 0; foreach (let item in {source}) {{ if (index == matched && ({key}).ToString() == text) {{ {statement} break; }} index += 1; }} }}"
        );
        events.push(Event {
            statement,
            input: EventInput::Row(self.number),
        });
        Ok(index)
    }

    pub(super) fn rust_source(&self) -> String {
        let n = self.number;
        let mut out = format!(
            "#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptRow{n} {{\n    index: i32,\n"
        );
        if self.key.is_some() {
            out.push_str("    key: String,\n");
        }
        for (index, field) in self.fields.iter().enumerate() {
            let _ = writeln!(out, "    binding_{index}: {},", field.rust);
        }
        out.push_str("}\n\n");
        out
    }

    pub(super) fn script_record(&self) -> String {
        let mut fields = "i32 Index".to_owned();
        if self.key.is_some() {
            fields.push_str(", string Key");
        }
        for (index, field) in self.fields.iter().enumerate() {
            let _ = write!(fields, ", {} Binding{index}", field.script);
        }
        format!("public record {}({fields});\n", self.row_type)
    }

    pub(super) fn script_source(&self, vm: &str) -> String {
        let n = self.number;
        let row = &self.row_type;
        let mut values = "index".to_owned();
        if let Some(key) = &self.key {
            let _ = write!(values, ", ({key}).ToString()");
        }
        for field in &self.fields {
            let _ = write!(values, ", {}", field.expression);
        }
        format!(
            "    static List<{row}> Collect{n}(in {vm} vm) {{\n        let mut rows = new List<{row}>();\n        let mut index = 0;\n        foreach (let item in {}) {{\n            rows.Add(new {row}({values}));\n            index += 1;\n        }}\n        return rows;\n    }}\n",
            self.source
        )
    }
}

pub(super) const RUST_SELECTION: &str = "#[derive(::yog_api::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct ScriptSelection { present: bool, key: String }\nimpl ScriptSelection {\n    fn selected(&self) -> Option<String> { self.present.then(|| self.key.clone()) }\n}\n";

pub(super) const SCRIPT_SELECTION: &str = "    public record SelectionValue(bool Present, string Key);\n    static SelectionValue Selection(string? key) => new SelectionValue(key != null, key ?? \"\");\n";
