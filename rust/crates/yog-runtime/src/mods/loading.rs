//! Loading mods.
use crate::api::machine::YOG_MOD_IDS;
use crate::globals::CURRENT_REGISTRATION;
use crate::globals::MOD_INFOS;
use crate::mods::handlers::hot_reloader;
use libloading::Symbol;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use substrate_lock::Locked;
use substrate_lock::ReadWrite;
use yog_abi::YogApi;
use yog_abi::{
    ABI_VERSION, MOD_REGISTER_SYMBOL, MOD_TEARDOWN_SYMBOL, ModRegisterFn, ModTeardownFn,
};
use yog_formats::manifest::Built;
use yog_hot_reload::LoadedModule;

// ── Mod loading ───────────────────────────────────────────────────────────────

pub(crate) type AbiVersionFn = unsafe extern "C" fn() -> u32;
/// Second arg is a null-terminated C string: the mod's `id` from its manifest.
pub(crate) type RegisterFn = unsafe extern "C" fn(*const YogApi, *const std::os::raw::c_char);

pub(crate) fn load_mods(dir: &Path, api: &YogApi) -> Result<(), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => {
            yog_logging::info!("no mods directory at {} — none loaded", dir.display());
            return Ok(());
        }
    };

    // First pass: what each `.yog` says about its mod.
    struct ModMeta {
        info: Built,
        yog_path: PathBuf,
    }
    let metas: Vec<ModMeta> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| yog_ids::Format::Mod.is(path))
        .map(|yog_path| ModMeta {
            info: read_mod_info(&yog_path),
            yog_path,
        })
        .collect();

    // Validate the entire graph before any registration or world content.
    let sorted = super::dependency_order::resolve(
        metas
            .iter()
            .map(|m| (m.info.id.as_str(), m.info.dependencies.as_slice())),
    )
    .map_err(|error| error.to_string())?;
    // Known before any registers: a mod's optional integrations with a Yog
    // mod loaded after it still see it.
    YOG_MOD_IDS
        .write_locked()
        .extend(metas.iter().map(|m| m.info.id.clone()));
    let mut available = HashSet::new();

    let mut loaded: Vec<LoadedModule> = Vec::new();
    for idx in sorted {
        let meta = &metas[idx];
        for dependency in &meta.info.dependencies {
            if !available.contains(dependency.as_str()) {
                return Err(format!(
                    "{} requires {dependency}, but that Yog mod failed to load; check yog-mods/ and restart.",
                    meta.info.id
                ));
            }
        }
        // No native at all: a Yog Script mod — the host loads its scripts.
        if meta.info.platforms.is_empty() {
            yog_logging::info!(
                "{}: no native (its Yog Script loads in the host)",
                meta.info.id
            );
            MOD_INFOS.locked().push(meta.info.clone());
            available.insert(meta.info.id.as_str());
            continue;
        }
        let lib_path = match extract_yog(&meta.yog_path) {
            Some(p) => p,
            None => {
                yog_logging::error!(
                    "no native for {} in {}",
                    yog_ids::platform::host_tag(),
                    meta.yog_path.display()
                );
                continue;
            }
        };
        if let Some(module) = load_mod_lib(&lib_path, api, &meta.info.id) {
            loaded.push(module);
            #[cfg(feature = "dev")]
            crate::mods::registrations::record(&meta.info.id, &meta.yog_path);
            MOD_INFOS.locked().push(meta.info.clone());
            available.insert(meta.info.id.as_str());
        }
    }
    yog_logging::info!("loaded {} mod(s) from {}", loaded.len(), dir.display());
    Ok(())
}

/// Loads `path` as a fresh generation of `mod_id` via the shared
/// `HotReloader`, validates its ABI, and calls its `yog_mod_register` —
/// tagging every handler it registers with the returned `LoadedModule` (see
/// `current_registration()`). On any failure the module (if it got as far
/// as being tracked by the `HotReloader`) is rejected: admitted calls drain,
/// then its host callbacks are purged and its optional teardown runs.
pub(crate) fn load_mod_lib(path: &Path, api: &YogApi, mod_id: &str) -> Option<LoadedModule> {
    let module = match unsafe { hot_reloader().load_initial(mod_id, path) } {
        Ok(m) => m,
        Err(e) => {
            yog_logging::error!("failed to load {}: {}", path.display(), e);
            return None;
        }
    };

    let abi = module.with_library(|lib| unsafe {
        let abi: Symbol<AbiVersionFn> = lib.get(b"yog_abi_version").ok()?;
        Some(abi())
    });
    match abi.flatten() {
        Some(v) if yog_abi::compatible(v) => {}
        Some(v) => {
            yog_logging::error!(
                "{}: ABI {} incompatible with runtime ABI {}",
                path.display(),
                v,
                ABI_VERSION
            );
            hot_reloader().reject(mod_id, &module);
            return None;
        }
        None => {
            yog_logging::error!("{} is not a Yog mod (no yog_abi_version)", path.display());
            hot_reloader().reject(mod_id, &module);
            return None;
        }
    }

    if let Err(e) = invoke_mod_register(&module, api, mod_id) {
        yog_logging::error!("{}: {}", path.display(), e);
        hot_reloader().reject(mod_id, &module);
        return None;
    }

    Some(module)
}

/// Calls a loaded module's `yog_mod_register`, tagging everything it
/// registers with `module` via `CURRENT_REGISTRATION` for the duration of
/// the call — used for both a mod's initial load and a later hot-reload.
pub(crate) fn invoke_mod_register(
    module: &LoadedModule,
    api: &YogApi,
    mod_id: &str,
) -> Result<(), String> {
    module
        .with_library(|lib| unsafe {
            let checked = lib.get::<ModRegisterFn>(MOD_REGISTER_SYMBOL).ok();
            let legacy = if checked.is_none() {
                Some(
                    lib.get::<RegisterFn>(b"yog_mod_register")
                        .map_err(|_| "missing yog_mod_register".to_string())?,
                )
            } else {
                None
            };
            let mod_id_c = std::ffi::CString::new(mod_id)
                .map_err(|_| format!("mod id {mod_id:?} holds a NUL"))?;
            // Capture the function pointer only while the generation is
            // alive. The retirement callback holds exclusive ownership of
            // the mapped library when it eventually invokes this pointer.
            let teardown = lib.get::<ModTeardownFn>(MOD_TEARDOWN_SYMBOL).ok();
            if checked.is_some() && teardown.is_none() {
                return Err("checked registration requires yog_mod_teardown".into());
            }
            if let Some(teardown) = teardown {
                let teardown = *teardown;
                let id = mod_id.to_owned();
                if !module.set_teardown(move |_| {
                    let stopped = teardown();
                    if !stopped {
                        yog_logging::error!(
                            "{}: native teardown failed; retired library remains mapped",
                            id
                        );
                    }
                    stopped
                }) {
                    return Err("module already retiring or has a teardown hook".into());
                }
            }
            // The context belongs to the calling thread, not to unrelated
            // concurrent registrations. Restore any outer context on return.
            let previous =
                CURRENT_REGISTRATION.with(|current| current.replace(Some(module.clone())));
            let accepted = if let Some(register) = checked {
                register(api as *const YogApi, mod_id_c.as_ptr())
            } else if let Some(register) = legacy {
                register(api as *const YogApi, mod_id_c.as_ptr());
                true
            } else {
                false
            };
            CURRENT_REGISTRATION.with(|current| current.replace(previous));
            if accepted {
                Ok(())
            } else {
                Err("native registration rejected".into())
            }
        })
        .unwrap_or_else(|| Err("module was unloaded before registration could run".to_string()))
}

/// What a mod file says about its mod: a `.yog`'s manifest; a bare native
/// library (or a `.yog` without one) goes by its file's stem.
pub(crate) fn read_mod_info(path: &Path) -> Built {
    let built = yog_ids::Format::Mod.is(path).then(|| {
        let file = std::fs::File::open(path).ok()?;
        let mut archive = zip::ZipArchive::new(file).ok()?;
        let mut entry = archive.by_name(yog_ids::archive::MANIFEST).ok()?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).ok()?;
        yog_data::read_bytes::<Built>(&bytes).ok()
    });
    built.flatten().unwrap_or_else(|| {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Built {
            id: stem.clone(),
            name: stem,
            ..Built::default()
        }
    })
}

pub(crate) fn extract_yog(path: &Path) -> Option<PathBuf> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let prefix = format!(
        "{}/{}/",
        yog_ids::archive::NATIVES,
        yog_ids::platform::host_tag()
    );
    let mut entry_name = None;
    for i in 0..archive.len() {
        let f = archive.by_index(i).ok()?;
        let name = f.name().ok()?;
        if name.starts_with(&prefix) && !name.ends_with('/') {
            entry_name = Some(name.to_string());
            break;
        }
    }
    let entry_name = entry_name?;
    let ext = Path::new(&entry_name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    // A fresh name per extraction: a hot reload must never truncate the
    // library the game still has mapped, and `dlopen` of an already-loaded
    // path would just hand back the old module.
    static EXTRACTIONS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = EXTRACTIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out =
        std::env::temp_dir().join(format!("yog-{}-{}-{}.{}", stem, std::process::id(), n, ext));
    let mut entry = archive.by_name(&entry_name).ok()?;
    let mut out_file = std::fs::File::create(&out).ok()?;
    std::io::copy(&mut entry, &mut out_file).ok()?;
    Some(out)
}
