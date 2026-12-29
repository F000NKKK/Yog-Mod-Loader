//! The native game-log sink for Yog Script's existing GameLog provider.
//! The host ABI has three levels and no category filter; unsupported trace
//! and debug are disabled, Critical uses the existing Error severity.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameLogLevel {
    Trace,
    Debug,
    Information,
    Warning,
    Error,
    Critical,
    None,
}

impl GameLogLevel {
    fn host_level(self) -> Option<crate::Level> {
        match self {
            Self::Trace | Self::Debug | Self::None => None,
            Self::Information => Some(crate::Level::Info),
            Self::Warning => Some(crate::Level::Warn),
            Self::Error | Self::Critical => Some(crate::Level::Error),
        }
    }
}

pub fn game_log_enabled(level: GameLogLevel, _category: &str) -> bool {
    level.host_level().is_some()
}

pub fn game_log_write(level: GameLogLevel, category: &str, message: &str, error: Option<&str>) {
    let Some(level) = level.host_level() else {
        return;
    };
    match (category.is_empty(), error) {
        (true, None) => crate::log(level, format_args!("{message}")),
        (true, Some(error)) => crate::log(level, format_args!("{message}\n{error}")),
        (false, None) => crate::log(level, format_args!("[{category}] {message}")),
        (false, Some(error)) => crate::log(level, format_args!("[{category}] {message}\n{error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_levels_match_the_available_host_severities() {
        for (level, expected) in [
            (GameLogLevel::Trace, None),
            (GameLogLevel::Debug, None),
            (GameLogLevel::Information, Some(crate::Level::Info)),
            (GameLogLevel::Warning, Some(crate::Level::Warn)),
            (GameLogLevel::Error, Some(crate::Level::Error)),
            (GameLogLevel::Critical, Some(crate::Level::Error)),
            (GameLogLevel::None, None),
        ] {
            assert_eq!(level.host_level(), expected);
            assert_eq!(game_log_enabled(level, "test"), expected.is_some());
        }
    }
}
