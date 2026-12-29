//! Safe `dlopen`/`dlclose` swap primitives for reloading a mod's native
//! library without leaving a dangling reference into retired code anywhere.
//!
//! Deliberately has no idea what a "mod" or a "registry entry" *is* — that
//! knowledge belongs to the host (`yog-runtime`, eventually), which
//! implements [`ModuleRegistry`] to repoint/purge whatever it actually
//! stores (event handlers, item registrations, ...). This crate only owns
//! the generic, testable-in-isolation part: tracking in-flight calls into a
//! loaded library and deferring the actual `dlclose` until it's provably
//! safe.
//!
//! The reload flow, end to end:
//! 1. Load the new `.so` alongside the old one — both are valid at once.
//! 2. [`HotReloader::reload`] calls [`ModuleRegistry::retarget`] so the host
//!    repoints every callback it owns from the old generation to the new
//!    one. No *new* call can reach the old module after this point.
//! 3. The old module is marked retiring. If nothing is currently executing
//!    inside it (no open [`CallGuard`]), it is `dlclose`'d immediately. If
//!    something is mid-call, it's unloaded lazily — the moment the last
//!    guard drops — since its in-flight count can only drain from here, not
//!    refill.
//! 4. Right before the actual `dlclose`, [`ModuleRegistry::purge`] runs as a
//!    final safety net, dropping anything still tagged with the retired
//!    generation even though `retarget` should already have moved it all.
//! 5. The host may install a generation-local teardown callback. It runs
//!    after the purge and before releasing the library, with new calls
//!    refused. Failed teardown leaves the library mapped but inaccessible.
//!
//! [`control`] is how a launcher asks a running game for a reload.

pub mod control;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use substrate_lock::Locked;

use libloading::Library;

/// One load of a given mod — every reload gets a new, strictly increasing
/// generation, even for the same mod id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModuleGeneration(u64);

/// The first generation handed out; 0 is never a valid generation.
const FIRST_GENERATION: u64 = 1;

/// Hands out strictly increasing [`ModuleGeneration`]s.
pub struct GenerationAllocator(AtomicU64);

impl Default for GenerationAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl GenerationAllocator {
    pub fn new() -> Self {
        Self(AtomicU64::new(FIRST_GENERATION))
    }

    pub fn next(&self) -> ModuleGeneration {
        ModuleGeneration(self.0.fetch_add(1, Ordering::SeqCst))
    }
}

type Teardown = Box<dyn FnOnce(&Library) -> bool + Send>;

struct Inner {
    generation: ModuleGeneration,
    library: Mutex<Option<Library>>,
    active: AtomicUsize,
    retiring: AtomicBool,
    on_retire: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    teardown: Mutex<Option<Teardown>>,
    pinned: AtomicBool,
}

/// Claim a quiescent retired generation once. Taking the library out of
/// its lock makes it inaccessible to dispatch immediately, but the local
/// owner keeps the code mapped throughout purge and teardown. No library
/// lock is held while running either callback.
fn try_unload(inner: &Inner) {
    if !inner.retiring.load(Ordering::SeqCst) || inner.active.load(Ordering::SeqCst) != 0 {
        return;
    }
    let library = {
        let mut slot = inner.library.locked();
        // Retirement is monotonic. A racing enter either counted itself
        // before observing retirement, or refuses the call and backs out.
        if inner.active.load(Ordering::SeqCst) != 0 {
            return;
        }
        let Some(library) = slot.take() else {
            return;
        };
        library
    };
    let purge = inner.on_retire.locked().take();
    let teardown = inner.teardown.locked().take();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(purge) = purge {
            purge();
        }
        teardown.is_none_or(|teardown| teardown(&library))
    }));
    if !matches!(result, Ok(true)) {
        // A failed shutdown cannot prove that no asynchronous service still
        // references native code. Fail closed: refuse dispatch forever, but
        // do not unmap its code. The host can report the pinned generation.
        inner.pinned.store(true, Ordering::SeqCst);
        std::mem::forget(library);
    }
}

/// A loaded native, tracking how many calls are currently executing inside
/// it so it can be unloaded the instant that's safe. Cheap to clone (an
/// `Arc` underneath) — every holder shares the same in-flight count and
/// retirement state.
#[derive(Clone)]
pub struct LoadedModule(Arc<Inner>);

impl LoadedModule {
    /// Loads a native library and tags it with `generation`.
    ///
    /// # Safety
    /// Inherits `libloading::Library::new`'s safety requirements: the
    /// native's load-time initializers (and later, its registered
    /// callbacks) must not violate Rust's invariants.
    pub unsafe fn load(
        path: &Path,
        generation: ModuleGeneration,
    ) -> Result<Self, libloading::Error> {
        let library = unsafe { Library::new(path) }?;
        Ok(LoadedModule(Arc::new(Inner {
            generation,
            library: Mutex::new(Some(library)),
            active: AtomicUsize::new(0),
            retiring: AtomicBool::new(false),
            on_retire: Mutex::new(None),
            teardown: Mutex::new(None),
            pinned: AtomicBool::new(false),
        })))
    }

    /// The running program itself as a module: for testing code that
    /// registers and dispatches through modules without a mod library.
    #[cfg(feature = "testing")]
    pub fn this_process(generation: ModuleGeneration) -> Result<Self, libloading::Error> {
        #[cfg(unix)]
        let library: Library = libloading::os::unix::Library::this().into();
        #[cfg(windows)]
        let library: Library = libloading::os::windows::Library::this()?.into();
        Ok(LoadedModule(Arc::new(Inner {
            generation,
            library: Mutex::new(Some(library)),
            active: AtomicUsize::new(0),
            retiring: AtomicBool::new(false),
            on_retire: Mutex::new(None),
            teardown: Mutex::new(None),
            pinned: AtomicBool::new(false),
        })))
    }

    pub fn generation(&self) -> ModuleGeneration {
        self.0.generation
    }

    /// Whether the library is still available to the loader. During
    /// retirement it becomes unavailable when teardown takes ownership,
    /// even though its code remains mapped until the callback completes.
    pub fn is_loaded(&self) -> bool {
        self.0.library.locked().is_some()
    }

    /// Whether failed teardown intentionally prevented physical unloading.
    /// No new calls or symbol access may reach a pinned generation.
    pub fn is_pinned(&self) -> bool {
        self.0.pinned.load(Ordering::SeqCst)
    }

    /// Install one generation-local shutdown callback before retirement.
    /// It runs after registry purge and while the library is still mapped.
    /// Returning false keeps the retired code mapped and prevents dispatch.
    /// Returns false if already installed or retirement was requested.
    pub fn set_teardown(&self, teardown: impl FnOnce(&Library) -> bool + Send + 'static) -> bool {
        let mut slot = self.0.teardown.locked();
        if self.is_retiring() || slot.is_some() {
            return false;
        }
        *slot = Some(Box::new(teardown));
        true
    }

    /// Whether this generation has been superseded by a newer one — `true`
    /// from the moment `retire` is called, even if the physical `dlclose`
    /// is still deferred (a call may be in flight). Callers dispatching a
    /// *new* call may check this first; [`enter`](Self::enter) also refuses
    /// retired generations so a stale router lookup cannot refill them.
    pub fn is_retiring(&self) -> bool {
        self.0.retiring.load(Ordering::SeqCst)
    }

    /// Looks up a symbol while the module accepts calls. A guard also
    /// protects the callback itself, including if it requests retirement.
    pub fn with_library<T>(&self, f: impl FnOnce(&Library) -> T) -> Option<T> {
        let _guard = self.enter()?;
        let library = self.0.library.locked();
        library.as_ref().map(f)
    }

    /// Marks the start of a call into this module's code. Returns `None` if
    /// retirement has started. Callers must not proceed in that case.
    /// Every JNI entry point that dispatches into a
    /// mod's registered callback should wrap that call in one of these (the
    /// integration point with `yog-runtime`'s existing `catch_unwind`-based
    /// `guard()` helper).
    pub fn enter(&self) -> Option<CallGuard<'_>> {
        // Count before checking retirement. SeqCst ensures an admitted
        // call cannot be missed by the retirement-side active count.
        self.0.active.fetch_add(1, Ordering::SeqCst);
        if self.is_retiring() {
            if self.0.active.fetch_sub(1, Ordering::SeqCst) == 1 {
                try_unload(&self.0);
            }
            return None;
        }
        Some(CallGuard(&self.0))
    }

    /// Marks this module retiring: no new [`enter`](Self::enter) calls will
    /// find it loaded going forward from the host's perspective once its
    /// callbacks are retargeted. Once no call is executing inside it,
    /// `on_hard_unload` purges host references, then the optional teardown
    /// drains native resources before the library is released.
    pub fn retire(&self, on_hard_unload: impl FnOnce() + Send + 'static) {
        {
            let mut slot = self.0.on_retire.locked();
            if self.is_retiring() {
                return;
            }
            *slot = Some(Box::new(on_hard_unload));
            self.0.retiring.store(true, Ordering::SeqCst);
        }
        try_unload(&self.0);
    }
}

/// RAII guard marking one in-flight call into a [`LoadedModule`]. Dropping
/// it may trigger that module's deferred hard-unload if it was retired
/// while this guard was outstanding and this was the last one. It borrows
/// the module (no reference count taken: the call is already holding it).
pub struct CallGuard<'a>(&'a Inner);

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        if self.0.active.fetch_sub(1, Ordering::SeqCst) == 1 {
            try_unload(self.0);
        }
    }
}

/// The contract a host implements so [`HotReloader`] can repoint/purge
/// whatever it actually stores — event handlers, item/block registrations,
/// network channel handlers, and so on — none of which this crate knows
/// about.
pub trait ModuleRegistry {
    /// Repoint every stored callback tagged with `from` to its equivalent
    /// in `to` (the newly loaded generation of the same mod), or drop it if
    /// `to` no longer provides an equivalent.
    fn retarget(&self, mod_id: &str, from: ModuleGeneration, to: ModuleGeneration);

    /// Drop every remaining entry tagged with `generation`. Called once,
    /// right before that generation's library is actually `dlclose`'d, as a
    /// final safety net even though `retarget` should already have moved
    /// everything off of it.
    fn purge(&self, generation: ModuleGeneration);
}

/// Orchestrates the load/reload lifecycle for a set of mods, keyed by mod
/// id, against a host-supplied [`ModuleRegistry`].
pub struct HotReloader<R: ModuleRegistry> {
    registry: Arc<R>,
    generations: GenerationAllocator,
    loaded: Mutex<HashMap<String, LoadedModule>>,
}

impl<R: ModuleRegistry + Send + Sync + 'static> HotReloader<R> {
    pub fn new(registry: R) -> Self {
        HotReloader {
            registry: Arc::new(registry),
            generations: GenerationAllocator::new(),
            loaded: Mutex::new(HashMap::new()),
        }
    }

    /// The first load of a mod — nothing to retarget/retire yet.
    ///
    /// # Safety
    /// See [`LoadedModule::load`].
    pub unsafe fn load_initial(
        &self,
        mod_id: impl Into<String>,
        path: &Path,
    ) -> Result<LoadedModule, libloading::Error> {
        let generation = self.generations.next();
        let module = unsafe { LoadedModule::load(path, generation)? };
        self.loaded.locked().insert(mod_id.into(), module.clone());
        Ok(module)
    }

    /// Loads `new_path` as the next generation of `mod_id`, retargets the
    /// registry onto it, and retires the previous generation (hard-unloaded
    /// immediately or deferred, per its in-flight call count).
    ///
    /// # Safety
    /// See [`LoadedModule::load`].
    pub unsafe fn reload(
        &self,
        mod_id: &str,
        new_path: &Path,
    ) -> Result<LoadedModule, libloading::Error> {
        let new_generation = self.generations.next();
        let new_module = unsafe { LoadedModule::load(new_path, new_generation)? };

        let old_module = self
            .loaded
            .locked()
            .insert(mod_id.to_string(), new_module.clone());

        if let Some(old_module) = old_module {
            let old_generation = old_module.generation();
            self.registry
                .retarget(mod_id, old_generation, new_generation);
            let registry = self.registry.clone();
            old_module.retire(move || registry.purge(old_generation));
        }

        Ok(new_module)
    }

    /// Reject a specific tracked generation and purge its host references.
    /// A delayed failure must never remove a newer replacement. Repeated
    /// rejection is harmless; a superseded generation already has a purge.
    pub fn reject(&self, mod_id: &str, module: &LoadedModule) -> bool {
        let removed = {
            let mut loaded = self.loaded.locked();
            if !loaded
                .get(mod_id)
                .is_some_and(|active| Arc::ptr_eq(&active.0, &module.0))
            {
                return false;
            }
            loaded.remove(mod_id)
        };
        let Some(removed) = removed else {
            return false;
        };
        let generation = removed.generation();
        let registry = self.registry.clone();
        removed.retire(move || registry.purge(generation));
        true
    }

    /// The currently-active module for `mod_id`, if any.
    pub fn active(&self, mod_id: &str) -> Option<LoadedModule> {
        self.loaded.locked().get(mod_id).cloned()
    }

    /// Every currently-active module, keyed by mod id.
    pub fn all_active(&self) -> Vec<(String, LoadedModule)> {
        self.loaded
            .locked()
            .iter()
            .map(|(id, module)| (id.clone(), module.clone()))
            .collect()
    }

    /// The host's [`ModuleRegistry`] implementation.
    pub fn registry(&self) -> &R {
        &self.registry
    }
}

#[cfg(all(test, feature = "testing"))]
mod lifecycle_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_panicking_library_callback_keeps_the_module_accessible() {
        let module = LoadedModule::this_process(GenerationAllocator::new().next())
            .expect("the test program as a module");

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            module.with_library(|_| panic!("callback failed"));
        }));

        assert!(result.is_err());
        assert!(module.is_loaded());
        assert!(module.with_library(|_| ()).is_some());
        module.retire(|| {});
        assert!(!module.is_loaded());
    }

    #[test]
    fn a_retired_module_unloads_once_the_last_call_returns() {
        let m = LoadedModule::this_process(GenerationAllocator::new().next())
            .expect("the test program as a module");
        let unloads = Arc::new(AtomicUsize::new(0));
        let guard = m.enter().expect("loaded");
        let u = unloads.clone();
        m.retire(move || {
            u.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(unloads.load(Ordering::SeqCst), 0, "a call is still inside");
        let second = m.enter();
        assert!(second.is_none(), "retirement refuses additional calls");
        drop(second);
        drop(guard);
        assert_eq!(
            unloads.load(Ordering::SeqCst),
            1,
            "unloaded when the last call returned"
        );
        assert!(m.enter().is_none(), "gone");
        m.retire(|| {});
        assert_eq!(unloads.load(Ordering::SeqCst), 1, "once");
    }

    #[test]
    fn calls_racing_a_retirement_never_run_in_an_unloaded_module() {
        for _ in 0..200 {
            let m = LoadedModule::this_process(GenerationAllocator::new().next())
                .expect("the test program as a module");
            let inside_after_unload = Arc::new(AtomicBool::new(false));
            let unloaded = Arc::new(AtomicBool::new(false));
            let callers: Vec<_> = (0..4)
                .map(|_| {
                    let (m, bad, gone) = (m.clone(), inside_after_unload.clone(), unloaded.clone());
                    std::thread::spawn(move || {
                        for _ in 0..200 {
                            if let Some(g) = m.enter() {
                                if gone.load(Ordering::SeqCst) {
                                    bad.store(true, Ordering::SeqCst);
                                }
                                drop(g);
                            }
                        }
                    })
                })
                .collect();
            let gone = unloaded.clone();
            m.retire(move || gone.store(true, Ordering::SeqCst));
            for c in callers {
                c.join().unwrap();
            }
            assert!(
                !inside_after_unload.load(Ordering::SeqCst),
                "a call ran after the unload"
            );
            assert!(unloaded.load(Ordering::SeqCst), "it did unload");
        }
    }
}
