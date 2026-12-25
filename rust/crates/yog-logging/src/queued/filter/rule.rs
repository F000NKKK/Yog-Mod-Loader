use yog_sync::Arc;

use super::InvalidCategoryPattern;
use super::{LogLevel, pattern::CategoryPattern};

/// A predicate can inspect the original provider name, category and level.
/// It is shared by all category loggers selecting this rule.
pub(super) type Predicate = Arc<dyn Fn(&str, &str, LogLevel) -> bool + Send + Sync>;

/// A configured filter rule, following the System.Logging provider/category
/// selection contract. A provider name matches either its full name or alias.
pub struct LoggerFilterRule {
    provider: Option<String>,
    category: Option<CategoryPattern>,
    pub(super) minimum: Option<LogLevel>,
    pub(super) predicate: Option<Predicate>,
}

impl LoggerFilterRule {
    /// Compile a category prefix or single-wildcard pattern. None selects
    /// any category/provider; a missing minimum inherits the default.
    ///
    /// # Errors
    /// The category has more than one wildcard.
    pub fn new(
        provider: Option<&str>,
        category: Option<&str>,
        minimum: Option<LogLevel>,
    ) -> Result<Self, InvalidCategoryPattern> {
        Ok(Self {
            provider: provider.map(str::to_owned),
            category: category.map(CategoryPattern::compile).transpose()?,
            minimum,
            predicate: None,
        })
    }

    /// The predicate is evaluated only if this rule is selected and its
    /// minimum level permits the event.
    #[must_use]
    pub fn with_filter(
        mut self,
        predicate: impl Fn(&str, &str, LogLevel) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.predicate = Some(Arc::new(predicate));
        self
    }

    pub(super) fn matches(
        &self,
        provider: &str,
        alias: Option<&str>,
        lower_category: &str,
    ) -> bool {
        self.provider
            .as_deref()
            .is_none_or(|name| name == provider || Some(name) == alias)
            && self
                .category
                .as_ref()
                .is_none_or(|p| p.matches(lower_category))
    }

    pub(super) fn specificity(&self) -> (bool, usize) {
        (
            self.provider.is_some(),
            self.category
                .as_ref()
                .map_or(0, CategoryPattern::specificity),
        )
    }
}
