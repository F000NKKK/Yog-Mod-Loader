//! Resolve the analyzer from the current product and validate its real LSP
//! protocol. Do not link the analyzer's transport into the coordinating CLI.
use std::path::{Path, PathBuf};

const COMPONENT: &str = "yog.script.analyzer";

pub(super) struct Analyzer {
    pub(super) program: PathBuf,
    pub(super) version: Option<String>,
}

impl Analyzer {
    pub(super) fn resolve(sibling: &Path) -> Result<Self, String> {
        let home = yog_home::Home::locate()?;
        let profile = home.active_profile()?;
        let components = home.active_components()?;
        let filename = format!("yog-script-analyzer{}", std::env::consts::EXE_SUFFIX);
        if profile.has_pins() && profile.pins(COMPONENT).is_none() {
            return Err("Yog Script Analyzer is not selected for this product".into());
        }
        if let Some(selected) = components.newest(COMPONENT) {
            let program = if selected.path.is_file() {
                selected.path.clone()
            } else {
                selected.path.join("bin").join(&filename)
            };
            if !program.is_file() {
                return Err(
                    "selected Yog Script Analyzer executable is missing; repair the product".into(),
                );
            }
            return Ok(Self {
                program,
                version: Some(selected.version.clone()),
            });
        }
        if profile.pins(COMPONENT).is_some() {
            return Err("selected Yog Script Analyzer is missing; repair the product".into());
        }
        let program = sibling.with_file_name(filename);
        if program.is_file() {
            Ok(Self {
                program,
                version: None,
            })
        } else {
            Err(
                "install Yog Script Analyzer alongside the CLI or select it in Yog Installer"
                    .into(),
            )
        }
    }
}
