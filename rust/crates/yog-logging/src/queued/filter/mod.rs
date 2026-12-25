//! Immutable rules selected when a category logger is bound. Logging an
//! event doesn't scan rules, normalize names or allocate filter state.

mod pattern;
mod rule;

use std::borrow::Cow;
use yog_sync::Arc;

use super::{CategoryLogger, QueuedLogger};
use crate::Level;
pub use pattern::InvalidCategoryPattern;
pub use rule::LoggerFilterRule;
use rule::Predicate;

/// Portable filter thresholds matching System.Logging.LogLevel. This is
/// separate from the existing three-level host ABI ([Level]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Trace,
    Debug,
    #[default]
    Information,
    Warning,
    Error,
    Critical,
    None,
}

impl From<Level> for LogLevel {
    fn from(level: Level) -> Self {
        match level {
            Level::Info => Self::Information,
            Level::Warn => Self::Warning,
            Level::Error => Self::Error,
        }
    }
}

/// Ordered configuration applied when binding a named provider/category.
/// Existing bound loggers keep their selected snapshot.
#[derive(Default)]
pub struct LoggerFilterOptions {
    minimum: LogLevel,
    rules: Vec<LoggerFilterRule>,
}

impl LoggerFilterOptions {
    #[must_use]
    pub fn new(minimum: LogLevel) -> Self {
        Self {
            minimum,
            rules: Vec::new(),
        }
    }

    pub fn add_rule(&mut self, rule: LoggerFilterRule) {
        self.rules.push(rule);
    }

    /// Resolve once: provider-specific beats provider-agnostic, then
    /// longest original category pattern, then latest matching rule.
    #[must_use]
    pub fn select(&self, provider: &str, alias: Option<&str>, category: &str) -> SelectedFilter {
        // Already lowercase ASCII needs no temporary allocation. A single
        // normalization serves every rule during binding.
        let lower = if category.is_ascii() && !category.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Borrowed(category)
        } else {
            Cow::Owned(category.to_lowercase())
        };
        let best = self
            .rules
            .iter()
            .filter(|rule| rule.matches(provider, alias, &lower))
            .max_by_key(|rule| rule.specificity());
        SelectedFilter {
            minimum: best.and_then(|rule| rule.minimum).unwrap_or(self.minimum),
            predicate: best.and_then(|rule| rule.predicate.clone()),
        }
    }

    /// Bind one provider/category to the existing shared queue and target.
    /// No new queue, scheduler or worker is allocated.
    #[must_use]
    pub fn bind<E>(
        &self,
        queue: &QueuedLogger<E>,
        provider: &str,
        alias: Option<&str>,
        category: &str,
    ) -> CategoryLogger<E> {
        CategoryLogger::new(
            queue.clone(),
            Arc::from(provider),
            Arc::from(category),
            self.select(provider, alias, category),
        )
    }
}

/// A selected threshold plus optional dynamic predicate. It no longer
/// depends on the rule list or the lifetime of the configuration.
#[derive(Clone)]
pub struct SelectedFilter {
    minimum: LogLevel,
    predicate: Option<Predicate>,
}

impl SelectedFilter {
    #[must_use]
    pub fn minimum(&self) -> LogLevel {
        self.minimum
    }

    /// Test the threshold before calling user code (including None).
    #[must_use]
    #[inline]
    pub fn allows(&self, provider: &str, category: &str, level: LogLevel) -> bool {
        level != LogLevel::None
            && level >= self.minimum
            && self
                .predicate
                .as_ref()
                .is_none_or(|filter| filter(provider, category, level))
    }
}
