//! A versioned line map next to the exact compiled native input. The source
//! and generated fingerprints allow a debugger to reject edited artifacts
//! rather than redirect a breakpoint to a different source revision.

use super::{artifacts, artifacts::Backend};
use std::{collections::BTreeMap, path::Path};
use yog_script_build::native::{NativeSource, RustSource, source_anchors};

pub(super) fn publish(
    root: &Path,
    sources: &[NativeSource<'_>],
    output: &RustSource,
) -> Result<(), String> {
    let texts: BTreeMap<_, _> = sources
        .iter()
        .map(|source| (source.name, source.text))
        .collect();
    let mut maps = Vec::new();
    for (name, code) in output.fragments() {
        let source = texts
            .get(name)
            .ok_or_else(|| format!("missing checked native source {name}"))?;
        let anchors = source_anchors(source, code)?;
        let entries = anchors
            .iter()
            .map(|anchor| {
                serde_json::json!({
                    "generatedLine": anchor.generated_line,
                    "sourceLine": anchor.source_line,
                    "sourceColumnUtf16": anchor.source_column_utf16,
                    "sourceStart": anchor.source_start,
                    "sourceEnd": anchor.source_end,
                })
            })
            .collect::<Vec<_>>();
        let generated = artifacts::relative_input(Backend::Rust, name)?
            .to_string_lossy()
            .replace('\\', "/");
        let value = serde_json::json!({
            "version": 1,
            "source": name,
            "generated": generated,
            "sourceFingerprint": fingerprint(source),
            "generatedFingerprint": fingerprint(code),
            "mappings": entries,
        });
        let json = serde_json::to_string(&value).map_err(|e| e.to_string())?;
        maps.push((name, json));
    }
    artifacts::publish(
        root,
        Backend::RustMap,
        maps.iter().map(|(name, map)| (*name, map.as_str())),
    )
}

// FNV-1a, stable across toolchains. This detects accidental source/artifact
// revision mismatches; it is not an authentication mechanism.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}
