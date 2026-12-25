use std::fmt;

use super::{LogLevel, StructuredLogEvent};

mod size;
use size::LayoutSize;

/// One precompiled selector; formatting does not parse the layout again.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Literal(String),
    Level,
    Category,
    Message,
    EventId,
    EventName,
    Error,
    Template,
    Field(String),
}

/// A small NLog-inspired layout over detached structured events. Unknown
/// renderers fail at configuration time; no arbitrary callback is evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLayout {
    parts: Vec<Part>,
    size: LayoutSize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidLayout {
    pub offset: usize,
}

impl fmt::Display for InvalidLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unknown or incomplete log layout renderer at byte {}",
            self.offset
        )
    }
}

impl std::error::Error for InvalidLayout {}

impl LogLayout {
    /// Compile literals and known renderers. `$$` writes one dollar.
    /// # Errors
    /// An unknown, empty or unterminated renderer.
    pub fn compile(pattern: &str) -> Result<Self, InvalidLayout> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut remaining = pattern;
        while let Some(at) = remaining.find('$') {
            literal.push_str(&remaining[..at]);
            let rest = &remaining[at..];
            if let Some(after) = rest.strip_prefix("$$") {
                literal.push('$');
                remaining = after;
                continue;
            }
            if let Some(renderer) = rest.strip_prefix("${") {
                let error = InvalidLayout {
                    offset: pattern.len() - rest.len(),
                };
                let (name, after) = renderer.split_once('}').ok_or_else(|| error.clone())?;
                let part = match name {
                    "level" => Part::Level,
                    "logger" => Part::Category,
                    "message" => Part::Message,
                    "event-id" => Part::EventId,
                    "event-name" => Part::EventName,
                    "exception" => Part::Error,
                    "message-template" => Part::Template,
                    name => {
                        let field = name
                            .strip_prefix("event-properties:item=")
                            .filter(|name| !name.is_empty())
                            .ok_or(error)?;
                        Part::Field(field.to_owned())
                    }
                };
                if !literal.is_empty() {
                    parts.push(Part::Literal(std::mem::take(&mut literal)));
                }
                parts.push(part);
                remaining = after;
            } else {
                literal.push('$');
                remaining = &rest[1..];
            }
        }
        literal.push_str(remaining);
        if !literal.is_empty() {
            parts.push(Part::Literal(literal));
        }
        let size = LayoutSize::compile(&parts);
        Ok(Self { parts, size })
    }

    /// Append to a target-owned reusable buffer. Missing optional metadata
    /// emits no text; an explicitly null field renders as `null`.
    /// # Errors
    /// The destination rejected a write.
    pub fn write_to(
        &self,
        event: &StructuredLogEvent,
        output: &mut impl fmt::Write,
    ) -> fmt::Result {
        for part in &self.parts {
            match part {
                Part::Literal(value) => output.write_str(value)?,
                Part::Level => output.write_str(level_name(event.level))?,
                Part::Category => output.write_str(&event.category)?,
                Part::Message => output.write_str(&event.message)?,
                Part::EventId => write!(output, "{}", event.event_id.id)?,
                Part::EventName => {
                    output.write_str(event.event_id.name.as_deref().unwrap_or(""))?
                }
                Part::Error => output.write_str(event.error.as_deref().unwrap_or(""))?,
                Part::Template => output.write_str(event.template.as_deref().unwrap_or(""))?,
                Part::Field(name) => {
                    if let Some(value) = event.field(name) {
                        write!(output, "{value}")?;
                    }
                }
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn render(&self, event: &StructuredLogEvent) -> String {
        // A sole textual renderer can allocate the result directly.
        match self.parts.as_slice() {
            [] => return String::new(),
            [Part::Literal(value)] => return value.clone(),
            [Part::Message] => return event.message.clone(),
            [Part::Category] => return event.category.to_string(),
            [Part::Level] => return level_name(event.level).to_owned(),
            [Part::EventName] => return event.event_id.name.clone().unwrap_or_default(),
            [Part::Error] => return event.error.clone().unwrap_or_default(),
            [Part::Template] => return event.template.as_deref().unwrap_or_default().to_owned(),
            [Part::EventId] => return event.event_id.id.to_string(),
            [Part::Field(name)] => {
                return event
                    .field(name)
                    .map(ToString::to_string)
                    .unwrap_or_default();
            }
            _ => {}
        }
        let mut output = String::with_capacity(self.size.lower_bound(event));
        self.write_to(event, &mut output)
            .expect("String formatting is infallible");
        output
    }
}

const fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "Trace",
        LogLevel::Debug => "Debug",
        LogLevel::Information => "Information",
        LogLevel::Warning => "Warning",
        LogLevel::Error => "Error",
        LogLevel::Critical => "Critical",
        LogLevel::None => "None",
    }
}
