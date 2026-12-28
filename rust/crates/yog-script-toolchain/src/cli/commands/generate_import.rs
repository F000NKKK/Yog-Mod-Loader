//! Generate source and exact wire metadata from a compiled import snapshot.

use std::io::Write;
use std::path::Path;
use yog_codegen_ys::interop::{GeneratedImport, ImportMetadata};

pub(super) const WORDS: &[&str] = &["generate-import"];
const USAGE: &str = "usage: yog generate imports <metadata.ydata> <address> <class> [--required]";

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    let (path, address, class, optional) = match rest {
        [path, address, class] => (path, address, class, true),
        [path, address, class, mode] if mode == "--required" => (path, address, class, false),
        _ => return Err(USAGE.into()),
    };
    let output = generate(Path::new(path), address, class, optional)?;
    std::io::stdout()
        .lock()
        .write_all(output.as_bytes())
        .map_err(|e| e.to_string())
}

fn generate(path: &Path, address: &str, class: &str, optional: bool) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let metadata: ImportMetadata = if yog_data::source::is_binary(&bytes) {
        yog_data::read_bytes(&bytes).map_err(|e| format!("{}: {e:?}", path.display()))?
    } else {
        let source = std::str::from_utf8(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        yog_data::from_text(source)
            .map_err(|e| format!("{}: {e:?}", path.display()))?
            .value
    };
    let generated = GeneratedImport::from_metadata(&metadata, address, class, optional)?;
    Ok(yog_data::to_text(&generated))
}
