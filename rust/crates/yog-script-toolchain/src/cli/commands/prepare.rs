//! `yog prepare`: generated workspace and bindings for an editor.

pub(super) const WORDS: &[&str] = &["prepare"];

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    let json = match rest {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => return Err("usage: yog prepare [--json]".into()),
    };
    let manifest = crate::cli::pipeline::ide::prepare()?;
    if json {
        let path = manifest
            .to_str()
            .ok_or("Cargo manifest path is not UTF-8")?;
        println!("{}", serde_json::json!({"manifestPath": path}));
    } else {
        println!("{}", manifest.display());
    }
    Ok(())
}
