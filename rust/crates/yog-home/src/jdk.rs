//! Runtime validation of a selected JDK rather than silently using PATH.

use std::path::Path;

/// A system JDK uses its actual Java version. Managed Temurin archives use
/// Adoptium's semver build identifier, which encodes a fourth version part.
pub(crate) fn matches(home: &Path, expected: &str, major: u32) -> bool {
    let identity = || {
        let release = std::fs::read_to_string(home.join("release")).ok()?;
        let actual = field(&release, "JAVA_VERSION=")?;
        if actual.split('.').next()?.parse::<u32>().ok()? != major {
            return None;
        }
        if actual == expected {
            return Some(());
        }
        let expected = semver::Version::parse(expected).ok()?;
        let mut parts = actual.split('.').map(str::parse::<u64>);
        let base = (
            parts.next()?.ok()?,
            parts.next()?.ok()?,
            parts.next()?.ok()?,
        );
        if base != (expected.major, expected.minor, expected.patch) {
            return None;
        }
        let fourth = parts.next().transpose().ok()?.unwrap_or(0);
        let runtime = field(&release, "JAVA_RUNTIME_VERSION=")?;
        let build = runtime
            .split_once('+')?
            .1
            .split('-')
            .next()?
            .parse::<u64>()
            .ok()?;
        let encoded = fourth.checked_mul(100_000_000)?.checked_add(build)?;
        let expected_build = expected
            .build
            .as_str()
            .split('.')
            .next()?
            .parse::<u64>()
            .ok()?;
        (encoded == expected_build).then_some(())
    };
    identity().is_some()
        && ["java", "javac"].into_iter().all(|program| {
            home.join("bin")
                .join(format!("{program}{}", std::env::consts::EXE_SUFFIX))
                .is_file()
        })
}

fn field<'a>(release: &'a str, key: &str) -> Option<&'a str> {
    release
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .map(|value| value.trim().trim_matches('"'))
}
