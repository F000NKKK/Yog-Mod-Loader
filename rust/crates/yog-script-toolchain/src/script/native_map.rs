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
) -> Result<String, String> {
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
    )?;
    // The same maps that were published next to the compilation inputs,
    // serialized once into an immutable copy linked into a debug binary.
    Ok(format!(
        "{{\"version\":1,\"maps\":[{}]}}",
        maps.iter()
            .map(|(_, map)| map.as_str())
            .collect::<Vec<_>>()
            .join(",")
    ))
}

pub(super) fn embedded_source(payload: &str) -> Result<String, String> {
    use yog_ids::native_debug as ids;
    let length = u32::try_from(payload.len()).map_err(|_| "native source map too large")?;
    let framed = ids::SOURCE_MAP_MAGIC
        .iter()
        .copied()
        .chain(length.to_le_bytes())
        .chain(payload.bytes())
        .collect::<Vec<_>>();
    let literal: String = framed
        .iter()
        .copied()
        .flat_map(std::ascii::escape_default)
        .map(char::from)
        .collect();
    let mach_section = format!(
        "{},{}",
        ids::SOURCE_MAP_MACH_SEGMENT,
        ids::SOURCE_MAP_MACH_SECTION
    );
    Ok(format!(
        "\n#[cfg(feature = {:?})]\n#[used]\n#[cfg_attr(target_vendor = \"apple\", unsafe(link_section = {mach_section:?}))]\n#[cfg_attr(not(target_vendor = \"apple\"), unsafe(link_section = {:?}))]\n#[unsafe(no_mangle)]\npub static {}: [u8; {}] = *b\"{literal}\";\n",
        ids::SOURCE_MAP_FEATURE,
        ids::SOURCE_MAP_SECTION,
        ids::SOURCE_MAP_SYMBOL,
        framed.len()
    ))
}

// FNV-1a, stable across toolchains. This detects accidental source/artifact
// revision mismatches; it is not an authentication mechanism.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}
