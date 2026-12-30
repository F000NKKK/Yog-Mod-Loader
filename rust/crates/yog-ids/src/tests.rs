//! The names hold together, and the generated copies are current.

use super::*;

#[test]
fn ids_are_composed_from_their_namespace() {
    assert_eq!(yog::STATE, "yog:state");
    assert_eq!(game::OVERWORLD, "minecraft:overworld");
    assert_eq!(image_scheme::ITEM, kind::ITEM);
    assert_eq!(split("stone"), ("minecraft", "stone"));
    assert_eq!(qualify("mymod:x"), "mymod:x");
    assert_eq!(Format::of(".yblock"), Some(Format::Block));
    assert_eq!(registry_of(kind::BIOME), "worldgen/biome");
    assert_eq!(Format::Anim.file("walk"), "walk.yanim");
}

#[test]
fn object_methods_keep_exact_contract_and_overload_identity() {
    let path = |contract, signature| object_method_address("test", contract, signature).unwrap();
    let unicode = path("I.Ряд<T>", "Get(i64):T?");
    assert_eq!(
        unicode,
        "test:object/member/492ed0a0d18fd0b43c543e/47657428693634293a543f"
    );
    assert!(valid_id(&unicode));
    assert_ne!(path("I.Row", "Get(i64):T?"), path("I.Row", "Get(i32):T?"));
    assert_ne!(path("I.Row", "Get(i64):T?"), path("I.row", "Get(i64):T?"));
    assert_ne!(path("a/b", "c"), path("a", "b/c"));
    assert!(object_method_address("bad:provider", "I", "M()").is_none());
    assert!(object_method_address("test", "", "M()").is_none());
    assert!(object_method_address("test", "I", "").is_none());
}

/// The hosts' copy (`java-common`), when this crate is in its repository.
#[test]
fn the_java_names_are_current() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../java-api/src/main/java/dev/yog/YogNames.java");
    let Ok(java) = std::fs::read_to_string(&file) else {
        return;
    };
    assert!(
        java == export::java(export::JAVA_PACKAGE, export::JAVA_CLASS),
        "{} is stale: cargo run -p yog-ids --bin yog-ids-export -- --java ../java-api/src/main/java/dev/yog dev.yog YogNames",
        file.display()
    );
}

#[test]
fn the_exports_name_every_group() {
    let ts = export::typescript();
    assert!(
        ts.contains("export const imageScheme = {") && ts.contains("  YOG: \"yog\","),
        "{ts}"
    );
    assert!(
        ts.contains("  block: { ext: \"yblock\", noun: \"block\", isData: true },"),
        "{ts}"
    );
    let java = export::java("dev.yog.generated", "YogNames");
    assert!(
        java.contains("public static final class ImageScheme {")
            && java.contains("public static final String STATE = \"yog:state\";"),
        "{java}"
    );
}

#[test]
fn the_generated_script_paths_are_shared_by_compiler_and_ide() {
    assert_eq!(project::SCRIPT_ROOT, "src/Mod.ys");
    assert_eq!(project::SCRIPT_GENERATED, "obj/script-generated");
    assert_eq!(project::SCRIPT_NATIVE, "obj/yog-script-native");
    assert_eq!(project::SCRIPT_IMPORTS, "obj/script-generated/imports");
    let ts = export::typescript();
    let java = export::java(export::JAVA_PACKAGE, export::JAVA_CLASS);
    for (name, value) in [
        ("SCRIPT_ROOT", project::SCRIPT_ROOT),
        ("SCRIPT_NATIVE_HOST", project::SCRIPT_NATIVE_HOST),
        ("SCRIPT_EXPORT_ATTRIBUTE", project::SCRIPT_EXPORT_ATTRIBUTE),
        ("SCRIPT_GENERATED", project::SCRIPT_GENERATED),
        ("SCRIPT_NATIVE", project::SCRIPT_NATIVE),
        ("SCRIPT_IMPORTS", project::SCRIPT_IMPORTS),
    ] {
        assert!(ts.contains(&format!("  {name}: \"{value}\",")));
        assert!(java.contains(&format!("String {name} = \"{value}\";")));
    }
}

#[test]
fn a_font_alias_stands_for_the_games_font() {
    assert_eq!(
        game_font_of(&font_alias(game_font::UNIFORM)).as_deref(),
        Some("minecraft:uniform")
    );
    assert_eq!(
        game_font_of(yog::DEFAULT_FONT).as_deref(),
        Some(game::DEFAULT_FONT)
    );
    assert_eq!(game_font_of("minecraft:uniform"), None);
    assert_eq!(game_font_of(yog::FONT_ALIAS), None);
}

#[test]
fn block_traits_fit_a_word() {
    assert!(block_trait::ALL_VALUES.len() <= u64::BITS as usize);
}

/// Every version Yog says it runs on has some host's properties (not
/// every loader exists for every version), and no host has a version Yog
/// doesn't list (in this crate's repository).
#[test]
fn the_game_versions_are_the_hosts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut hosted = std::collections::BTreeSet::new();
    for loader in ["fabric", "forge", "neoforge"] {
        let Ok(entries) = std::fs::read_dir(root.join(loader).join("versions")) else {
            return;
        };
        for e in entries.flatten() {
            let Some(v) = e
                .path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
            else {
                continue;
            };
            assert!(
                game_version::ALL_VALUES.contains(&v.as_str()),
                "{loader}/versions/{v} isn't one Yog lists"
            );
            hosted.insert(v);
        }
    }
    for v in game_version::ALL_VALUES {
        assert!(hosted.contains(*v), "no host has {v}");
    }
}

#[test]
fn script_targets_and_manifest_keys_are_generated() {
    let ts = export::typescript();
    assert!(ts.contains("export const scriptTarget = {"));
    assert!(ts.contains("export const scriptManifest = {"));
    for (name, value) in [
        ("JVM", script_target::JVM),
        ("RUST", script_target::RUST),
        ("SHARED", script_target::SHARED),
        ("SECTION", script_manifest::SECTION),
        ("TARGET", script_manifest::TARGET),
        ("FILES", script_manifest::FILES),
        ("IMPORTS", script_manifest::IMPORTS),
        ("IMPORT_METADATA", script_manifest::IMPORT_METADATA),
        ("IMPORT_ADDRESS", script_manifest::IMPORT_ADDRESS),
        ("IMPORT_CLASS", script_manifest::IMPORT_CLASS),
        ("IMPORT_REQUIRED", script_manifest::IMPORT_REQUIRED),
        ("DEFAULT_TARGET", script_manifest::DEFAULT_TARGET),
    ] {
        assert!(ts.contains(&format!("  {name}: {value:?},")));
    }
    assert!(is_authored_script_path("src/Foo.ys"));
    assert!(is_authored_script_path("src/models/Part.ys"));
    for invalid in [
        "src/../Foo.ys",
        "src//Foo.ys",
        "src/Foo.yns",
        "obj/Foo.ys",
        "src\\Foo.ys",
    ] {
        assert!(!is_authored_script_path(invalid), "{invalid}");
    }
}
