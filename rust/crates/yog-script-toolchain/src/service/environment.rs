//! Per-job build options, never the identity or environment of the daemon.
//! An absent option explicitly clears any inherited value from startup.
use serde::{Deserialize, Serialize};
use std::io;
use tokio::process::Command;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct JobEnvironment {
    targets: Option<String>,
    api_path: Option<String>,
    api_version: Option<String>,
    diagnostics: Option<String>,
    java_home: Option<String>,
}

impl JobEnvironment {
    pub(super) fn capture() -> io::Result<Self> {
        use yog_ids::env;
        Ok(Self {
            targets: read(env::TARGETS)?,
            api_path: read(env::API_PATH)?,
            api_version: read(env::API_VERSION)?,
            diagnostics: read(env::DIAGNOSTICS)?,
            java_home: read("JAVA_HOME")?,
        })
    }

    pub(super) fn apply(&self, command: &mut Command) {
        use yog_ids::env;
        for (name, value) in [
            (env::TARGETS, &self.targets),
            (env::API_PATH, &self.api_path),
            (env::API_VERSION, &self.api_version),
            (env::DIAGNOSTICS, &self.diagnostics),
            ("JAVA_HOME", &self.java_home),
        ] {
            if let Some(value) = value {
                command.env(name, value);
            } else {
                command.env_remove(name);
            }
        }
    }
}

fn read(name: &str) -> io::Result<Option<String>> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name}: {error}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_identity_and_tool_path_are_not_job_options() {
        for name in ["YOG_HOME", "YOG_PRODUCT_ID", "PATH", "RUSTUP_TOOLCHAIN"] {
            let frame = serde_json::json!({(name): "other"});
            assert!(serde_json::from_value::<JobEnvironment>(frame).is_err());
        }
    }
}
