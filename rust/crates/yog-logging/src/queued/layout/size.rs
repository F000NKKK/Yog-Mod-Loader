use super::{Part, level_name};
use crate::queued::StructuredLogEvent;

/// Counts known-length selectors once when compiling a layout. Dynamic
/// structured fields are not inspected twice just to predict allocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct LayoutSize {
    literal: usize,
    level: usize,
    category: usize,
    message: usize,
    event_id: usize,
    event_name: usize,
    error: usize,
    template: usize,
}

impl LayoutSize {
    pub(super) fn compile(parts: &[Part]) -> Self {
        let mut size = Self::default();
        for part in parts {
            match part {
                Part::Literal(text) => size.literal += text.len(),
                Part::Level => size.level += 1,
                Part::Category => size.category += 1,
                Part::Message => size.message += 1,
                Part::EventId => size.event_id += 1,
                Part::EventName => size.event_name += 1,
                Part::Error => size.error += 1,
                Part::Template => size.template += 1,
                Part::Field(_) => {}
            }
        }
        size
    }

    pub(super) fn lower_bound(&self, event: &StructuredLogEvent) -> usize {
        [
            (self.level, level_name(event.level).len()),
            (self.category, event.category.len()),
            (self.message, event.message.len()),
            (self.event_id, decimal_len(event.event_id.id)),
            (self.event_name, text_len(event.event_id.name.as_deref())),
            (self.error, text_len(event.error.as_deref())),
            (self.template, text_len(event.template.as_deref())),
        ]
        .into_iter()
        .fold(self.literal, |total, (count, len)| {
            total.saturating_add(count.saturating_mul(len))
        })
    }
}

fn text_len(text: Option<&str>) -> usize {
    text.map_or(0, str::len)
}

fn decimal_len(value: i32) -> usize {
    let digits = value.unsigned_abs().checked_ilog10().unwrap_or(0) as usize + 1;
    digits + usize::from(value < 0)
}
