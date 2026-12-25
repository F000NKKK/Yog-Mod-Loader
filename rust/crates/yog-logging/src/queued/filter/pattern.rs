use std::fmt;

/// Invalid category rule: the contract permits at most one wildcard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidCategoryPattern;

impl fmt::Display for InvalidCategoryPattern {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("a logging rule's category holds one '*' at most")
    }
}

impl std::error::Error for InvalidCategoryPattern {}

/// Category patterns are normalized once during configuration, not on each
/// category binding or log attempt.
pub(super) struct CategoryPattern {
    prefix: String,
    suffix: Option<String>,
    specificity: usize,
}

impl CategoryPattern {
    pub(super) fn compile(pattern: &str) -> Result<Self, InvalidCategoryPattern> {
        let specificity = pattern.encode_utf16().count();
        let lower = pattern.to_lowercase();
        let (prefix, suffix) = match lower.split_once('*') {
            Some((_, suffix)) if suffix.contains('*') => return Err(InvalidCategoryPattern),
            Some((prefix, suffix)) => (prefix.to_owned(), Some(suffix.to_owned())),
            None => (lower, None),
        };
        Ok(Self {
            prefix,
            suffix,
            specificity,
        })
    }

    pub(super) fn matches(&self, category: &str) -> bool {
        if !category.starts_with(&self.prefix) {
            return false;
        }
        // Prefix and suffix must not overlap. Their UTF-8 byte lengths are
        // exact spans of the matched string; ranking uses UTF-16 as on JVM.
        self.suffix.as_ref().is_none_or(|suffix| {
            category.len() - self.prefix.len() >= suffix.len() && category.ends_with(suffix)
        })
    }

    pub(super) fn specificity(&self) -> usize {
        self.specificity
    }
}
