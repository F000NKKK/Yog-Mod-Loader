//! Exercise the real exported SDK lifecycle against a host which retains
//! native pointers, including rejected registration, reentrant export and
//! callback destruction after the host's purge. Each scenario runs in a
//! separate process, just as each mapped library owns a generation.
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use yog_abi::{
    ABI_VERSION, YogApi, YogBus, YogBytes, YogGfxApi, YogHandlerFn, YogReply, YogStatus, YogStr,
    status,
};
use yog_api::event::{block::Insert, server::game::Tick};
use yog_api::mirror::{Clock, MirrorSpec};
use yog_api::{Event, Message, Mod, Registry, Service};
use yog_data::atom::local;

type Handler = (usize, YogHandlerFn);
static PROVIDERS: Mutex<Option<HashMap<u32, Handler>>> = Mutex::new(None);
static EVENTS: Mutex<Vec<(u32, Handler)>> = Mutex::new(Vec::new());
static DROPPED: AtomicUsize = AtomicUsize::new(0);
static CALLED: AtomicUsize = AtomicUsize::new(0);
static STOPPED: AtomicUsize = AtomicUsize::new(0);

struct Capture;
impl Drop for Capture {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Ordering::SeqCst);
    }
}
impl Capture {
    fn use_it(&self) {
        CALLED.fetch_add(1, Ordering::SeqCst);
    }
}

unsafe extern "C" fn atom(_: *mut c_void, name: YogStr) -> u32 {
    local::intern(unsafe { name.as_str() })
}
unsafe extern "C" fn atom_name(_: *mut c_void, id: u32) -> YogStr {
    local::name(id).map_or(YogStr::EMPTY, YogStr::from_str)
}
unsafe extern "C" fn call(_: *mut c_void, _: u32, _: YogBytes, _: *const YogReply) -> YogStatus {
    status::NO_HANDLER
}
unsafe extern "C" fn emit(_: *mut c_void, _: u32, _: YogBytes, _: *const YogReply) -> YogStatus {
    status::OK
}
unsafe extern "C" fn on(_: *mut c_void, address: u32, _: i32, ud: *mut c_void, f: YogHandlerFn) {
    EVENTS.lock().unwrap().push((address, (ud as usize, f)));
}
unsafe extern "C" fn provide(
    _: *mut c_void,
    address: u32,
    ud: *mut c_void,
    f: YogHandlerFn,
) -> YogStatus {
    use std::collections::hash_map::Entry;
    let mut slot = PROVIDERS.lock().unwrap();
    match slot.get_or_insert_with(HashMap::new).entry(address) {
        Entry::Vacant(entry) => {
            entry.insert((ud as usize, f));
            status::OK
        }
        Entry::Occupied(_) => status::FAILED,
    }
}
unsafe extern "C" fn provided(_: *mut c_void, address: u32) -> bool {
    PROVIDERS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|p| p.contains_key(&address))
}
unsafe extern "C" fn gfx() -> *const YogGfxApi {
    ptr::null()
}

static BUS: YogBus = YogBus {
    abi_version: ABI_VERSION,
    size: size_of::<YogBus>() as u32,
    ctx: ptr::null_mut(),
    resolve: atom,
    call,
    emit,
    on,
    provide,
    provided,
    atom,
    atom_name,
};
static API: YogApi = YogApi {
    abi_version: ABI_VERSION,
    size: size_of::<YogApi>() as u32,
    bus: &BUS,
    gfx,
};

struct Demo;
impl Mod for Demo {
    fn register(registry: &mut Registry) {
        let captured = Capture;
        registry.after::<Tick, _>(move |_, _| captured.use_it());
        let captured = Capture;
        assert!(registry.provide::<Insert>(move |_, _| {
            captured.use_it();
            true
        }));
        let captured = Capture;
        assert!(!registry.provide::<Insert>(move |_, _| {
            captured.use_it();
            true
        }));
        let spec = MirrorSpec {
            name: "test:mirror".into(),
            space: "test:space".into(),
            fields: vec![],
            clock: Clock::Server,
        };
        let captured = Capture;
        assert!(registry.provide_mirror(&spec, move |_| captured.use_it()));
        let captured = Capture;
        assert!(!registry.provide_mirror(&spec, move |_| captured.use_it()));
        let captured = Capture;
        registry.schedule_repeating(1, move || captured.use_it());
        let captured = Capture;
        registry.loot_function("test:loot", move |_, _| captured.use_it());
        // Even a scoped worker borrowing the Registry may not register an
        // untagged pointer on the wrong host thread.
        let before = EVENTS.lock().unwrap().len();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let captured = Capture;
                registry.after::<Tick, _>(move |_, _| captured.use_it());
            });
        });
        assert_eq!(EVENTS.lock().unwrap().len(), before);
        if std::env::var("YOG_SDK_LIFECYCLE_CASE").as_deref() == Ok("panic") {
            panic!("intentional partial registration");
        }
    }

    fn shutdown() -> bool {
        assert!(PROVIDERS.lock().unwrap().is_none());
        assert!(EVENTS.lock().unwrap().is_empty());
        assert_eq!(DROPPED.load(Ordering::SeqCst), 4);
        STOPPED.fetch_add(1, Ordering::SeqCst);
        std::env::var("YOG_SDK_LIFECYCLE_CASE").as_deref() != Ok("pin")
    }
}
yog_api::export_mod!(Demo);

#[test]
fn generation_lifecycle() {
    // Separate process per test case; the real macro's generation cannot be
    // reopened once closed, just like a loaded .so/.dll.
    let Ok(case) = std::env::var("YOG_SDK_LIFECYCLE_CASE") else {
        for case in ["success", "panic", "pin"] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "generation_lifecycle", "--nocapture"])
                .env("YOG_SDK_LIFECYCLE_CASE", case)
                .status()
                .unwrap();
            assert!(status.success(), "scenario {case}");
        }
        return;
    };
    assert_eq!(
        unsafe { yog_mod_register_v2(&API, c"test".as_ptr()) },
        case != "panic"
    );
    assert_eq!(DROPPED.load(Ordering::SeqCst), 3); // rejected service, mirror, other thread
    assert!(!unsafe { yog_mod_register_v2(&API, c"test".as_ptr()) });
    // Exported calls get a usable bus but no registration authority.
    let mut export = unsafe { Registry::__from_export(&API) };
    let captured = Capture;
    assert!(!export.provide::<Insert>(move |_, _| {
        captured.use_it();
        true
    }));
    assert_eq!(DROPPED.load(Ordering::SeqCst), 4);

    let tick = Tick {}.to_bytes();
    for &(address, (ud, handler)) in EVENTS.lock().unwrap().iter() {
        if address == local::intern(Tick::ADDRESS) {
            assert_eq!(
                unsafe {
                    handler(
                        ud as *mut c_void,
                        YogBytes::new(&tick),
                        &YogReply::discard(),
                    )
                },
                status::OK
            );
        }
    }
    assert_eq!(CALLED.load(Ordering::SeqCst), 2); // event and repeating task
    let provider = PROVIDERS.lock().unwrap().as_ref().unwrap()[&local::intern(Insert::ADDRESS)];
    let request = Insert {
        block_id: "test:crate".into(),
        pos: yog_api::BlockPos::new(0, 0, 0),
        dimension: "minecraft:overworld".into(),
        item_id: "minecraft:stone".into(),
        count: 1,
        nbt: String::new(),
        simulate: true,
    }
    .to_bytes();
    let mut reply = Vec::new();
    assert_eq!(
        unsafe {
            (provider.1)(
                provider.0 as *mut c_void,
                YogBytes::new(&request),
                &YogReply::to_vec(&mut reply),
            )
        },
        status::OK
    );
    assert_eq!(bool::from_bytes(&reply), Some(true));

    // The host removes every pointer before teardown: it won't call them
    // after this point. User shutdown runs before the SDK drops captures.
    PROVIDERS.lock().unwrap().take();
    EVENTS.lock().unwrap().clear();
    assert_eq!(unsafe { yog_mod_teardown() }, case != "pin");
    assert_eq!(STOPPED.load(Ordering::SeqCst), 1);
    assert_eq!(
        DROPPED.load(Ordering::SeqCst),
        if case == "pin" { 4 } else { 9 }
    );
    assert!(!unsafe { yog_mod_teardown() });
    assert_eq!(STOPPED.load(Ordering::SeqCst), 1);
}
