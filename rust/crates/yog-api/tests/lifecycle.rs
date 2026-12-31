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
static OBJECT_DROPPED: AtomicUsize = AtomicUsize::new(0);
static SPACES: AtomicUsize = AtomicUsize::new(0);
static REMOTE_RELEASED: Mutex<Vec<i64>> = Mutex::new(Vec::new());
struct Object;
const OBJECT_CONTRACT: &str = "Test.IObject";
const OBJECT_MEMBER: &str = "Twice(i64):i64?";
unsafe extern "C" fn object_method(
    _: *mut c_void,
    payload: YogBytes,
    reply: *const YogReply,
) -> YogStatus {
    unsafe {
        yog_api::__yog_serve_object(payload, reply, OBJECT_CONTRACT, |_: &Object, value: i64| {
            match value {
                -1 => None,
                -2 => panic!("intentional object method failure"),
                _ => Some(value.wrapping_mul(2)),
            }
        })
    }
}

#[path = "lifecycle/bound_objects.rs"]
mod bound_objects;

impl Drop for Object {
    fn drop(&mut self) {
        OBJECT_DROPPED.fetch_add(1, Ordering::SeqCst);
    }
}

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
unsafe extern "C" fn call(
    _: *mut c_void,
    address: u32,
    payload: YogBytes,
    reply: *const YogReply,
) -> YogStatus {
    use yog_api::event::bus::OpenObjectSpace;
    if address
        == local::intern(&yog_api::yog_ids::join(
            "remote",
            yog_api::yog_ids::object_lease::VIEW,
        ))
    {
        let Some(request) =
            yog_api::ObjectCall::<String>::from_bytes(unsafe { payload.as_slice() })
        else {
            return status::BAD_PAYLOAD;
        };
        let reference = request.reference;
        // Test host simulates an independent remote provider. A stale sender
        // reference must not be used to mint a new independent lease.
        let valid = reference.space == 88
            && reference.object == 7
            && reference.lease == 3
            && reference.contract == "Remote.IExample"
            && request.args == "Remote.IExample"
            && !REMOTE_RELEASED.lock().unwrap().contains(&3);
        let result = valid.then_some(yog_api::ObjectLease {
            lease: 4,
            ..reference
        });
        unsafe { YogReply::send(reply, &result.to_bytes()) };
        return status::OK;
    }
    if address
        == local::intern(&yog_api::yog_ids::join(
            "remote",
            yog_api::yog_ids::object_lease::RELEASE,
        ))
    {
        let Some(reference) = yog_api::ObjectLease::from_bytes(unsafe { payload.as_slice() })
        else {
            return status::BAD_PAYLOAD;
        };
        assert_eq!(reference.space, 88);
        assert_eq!(reference.object, 7);
        assert_eq!(reference.contract, "Remote.IExample");
        REMOTE_RELEASED.lock().unwrap().push(reference.lease);
        unsafe { YogReply::send(reply, &true.to_bytes()) };
        return status::OK;
    }
    if address != local::intern(OpenObjectSpace::ADDRESS) {
        let handler = PROVIDERS
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|p| p.get(&address).copied());
        return match handler {
            Some((ud, handler)) => unsafe { handler(ud as *mut c_void, payload, reply) },
            None => status::NO_HANDLER,
        };
    }
    if OpenObjectSpace::from_bytes(unsafe { payload.as_slice() }).is_none() {
        return status::BAD_PAYLOAD;
    }
    let epoch = SPACES.fetch_add(1, Ordering::SeqCst) as i64 + 1;
    unsafe { YogReply::send(reply, &Some(epoch).to_bytes()) };
    status::OK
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

struct TestClock;
struct Application(yog_api::di::Arc<TestClock>);
static DI_ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

struct Demo;
impl Mod for Demo {
    fn configure_services(
        builder: &mut yog_api::di::ContainerBuilder,
    ) -> Result<(), yog_api::di::Error> {
        use yog_api::di::{Arc, Error, Lifetime, dependency};
        let case = std::env::var("YOG_SDK_LIFECYCLE_CASE").unwrap_or_default();
        if !case.starts_with("di-") {
            return Ok(());
        }
        if case != "di-invalid" {
            builder
                .register::<TestClock, _, _>(Lifetime::Singleton, (), |()| Arc::new(TestClock))?;
            builder.on_dispose_async::<TestClock, _, _>(|_| async {
                assert_eq!(
                    *DI_ORDER.lock().unwrap(),
                    ["configured", "registered", "scoped"]
                );
                DI_ORDER.lock().unwrap().push("singleton");
                Ok(())
            })?;
        }
        builder.register::<Application, _, _>(
            Lifetime::Scoped,
            dependency::<TestClock>(),
            |clock| Arc::new(Application(clock)),
        )?;
        builder.on_dispose_async::<Application, _, _>(|application| async move {
            use yog_script_runtime::Task;
            // Captures were released before the disposer runs. This
            // disposer now holds the sole scoped-service handle.
            assert_eq!(Arc::strong_count(&application), 1);
            assert!(PROVIDERS.lock().unwrap().is_none());
            assert!(EVENTS.lock().unwrap().is_empty());
            Task::start_delay(std::time::Duration::from_millis(5))
                .observe()
                .await
                .map_err(|e| Error::disposer::<Application>(e.to_string()))?;
            DI_ORDER.lock().unwrap().push("scoped");
            if std::env::var("YOG_SDK_LIFECYCLE_CASE").as_deref() == Ok("di-dispose-error") {
                return Err(Error::disposer::<Application>(
                    "intentional disposer failure",
                ));
            }
            Ok(())
        })?;
        DI_ORDER.lock().unwrap().push("configured");
        Ok(())
    }

    fn register_with_services(
        registry: &mut Registry,
        services: &yog_api::di::Scope,
    ) -> Result<(), yog_api::di::Error> {
        use yog_api::di::{Arc, Error};
        let case = std::env::var("YOG_SDK_LIFECYCLE_CASE").unwrap_or_default();
        if !case.starts_with("di-") {
            Self::register(registry);
            return Ok(());
        }
        let application = services.resolve::<Application>()?;
        assert!(Arc::ptr_eq(
            &application.0,
            &services.resolve::<TestClock>()?
        ));
        assert!(Arc::ptr_eq(
            &application,
            &services.resolve::<Application>()?
        ));
        registry.after::<Tick, _>(move |_, _| {
            std::hint::black_box(&application);
            CALLED.fetch_add(1, Ordering::SeqCst);
        });
        DI_ORDER.lock().unwrap().push("registered");
        if case == "di-register-panic" {
            panic!("intentional partial registration");
        }
        if case == "di-register-error" {
            return Err(Error::factory::<Application>(
                "intentional registration failure",
            ));
        }
        Ok(())
    }

    fn register(registry: &mut Registry) {
        assert!(registry.__provide_object_lifetime());
        assert!(!registry.__provide_object_lifetime());
        assert!(registry.__provide_object_method(OBJECT_CONTRACT, OBJECT_MEMBER, object_method));
        assert!(!registry.__provide_object_method(OBJECT_CONTRACT, OBJECT_MEMBER, object_method));
        bound_objects::register(registry);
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
        if std::env::var("YOG_SDK_LIFECYCLE_CASE")
            .unwrap_or_default()
            .starts_with("di-")
        {
            assert!(PROVIDERS.lock().unwrap().is_none());
            assert!(EVENTS.lock().unwrap().is_empty());
            STOPPED.fetch_add(1, Ordering::SeqCst);
            return true;
        }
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
        for case in [
            "success",
            "panic",
            "pin",
            "di-success",
            "di-invalid",
            "di-register-panic",
            "di-register-error",
            "di-dispose-error",
        ] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "generation_lifecycle", "--nocapture"])
                .env("YOG_SDK_LIFECYCLE_CASE", case)
                .status()
                .unwrap();
            assert!(status.success(), "scenario {case}");
        }
        return;
    };
    if case.starts_with("di-") {
        assert_eq!(
            unsafe { yog_mod_register_v2(&API, c"test".as_ptr()) },
            matches!(case.as_str(), "di-success" | "di-dispose-error")
        );
        if case == "di-invalid" {
            assert!(EVENTS.lock().unwrap().is_empty());
            assert!(PROVIDERS.lock().unwrap().is_none());
        } else {
            assert_eq!(*DI_ORDER.lock().unwrap(), ["configured", "registered"]);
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
            assert_eq!(CALLED.load(Ordering::SeqCst), 1);
        }
        PROVIDERS.lock().unwrap().take();
        EVENTS.lock().unwrap().clear();
        assert_eq!(unsafe { yog_mod_teardown() }, case != "di-dispose-error");
        assert_eq!(STOPPED.load(Ordering::SeqCst), 1);
        if case == "di-invalid" {
            assert_eq!(*DI_ORDER.lock().unwrap(), ["configured"]);
        } else {
            assert_eq!(
                *DI_ORDER.lock().unwrap(),
                ["configured", "registered", "scoped", "singleton"]
            );
        }
        assert!(!unsafe { yog_mod_teardown() });
        return;
    }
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

    let objects = yog_api::__object_store();
    let reference = objects
        .publish_shared_views(
            OBJECT_CONTRACT,
            std::sync::Arc::new(Object),
            &["Test.IView"],
        )
        .unwrap();
    let invoke = |path, payload: &[u8]| {
        let address = yog_api::yog_ids::join("test", path);
        let (ud, handler) = PROVIDERS.lock().unwrap().as_ref().unwrap()[&local::intern(&address)];
        let mut reply = Vec::new();
        let status = unsafe {
            handler(
                ud as *mut c_void,
                YogBytes::new(payload),
                &YogReply::to_vec(&mut reply),
            )
        };
        (status, reply)
    };
    let retain = yog_api::yog_ids::object_lease::RETAIN;
    let release = yog_api::yog_ids::object_lease::RELEASE;
    let view = yog_api::yog_ids::object_lease::VIEW;
    let view_request = |reference: &yog_api::ObjectLease, contract: &str| {
        yog_api::ObjectCall {
            reference: reference.clone(),
            args: contract.to_owned(),
        }
        .to_bytes()
    };
    assert_eq!(invoke(view, &[]).0, status::BAD_PAYLOAD);
    let (st, frame) = invoke(view, &view_request(&reference, "Test.IView"));
    assert_eq!(st, status::OK);
    let viewed = Option::<yog_api::ObjectLease>::from_bytes(&frame)
        .unwrap()
        .unwrap();
    assert_eq!(
        (viewed.object, viewed.space),
        (reference.object, reference.space)
    );
    assert_ne!(viewed.lease, reference.lease);
    assert_eq!(viewed.contract, "Test.IView");
    let (st, frame) = invoke(view, &view_request(&reference, "Test.Other"));
    assert_eq!(
        (st, Option::<yog_api::ObjectLease>::from_bytes(&frame)),
        (status::OK, Some(None))
    );
    assert_eq!(invoke(release, &viewed.to_bytes()).0, status::OK);
    let (st, reply) = invoke(retain, &reference.to_bytes());
    assert_eq!(st, status::OK);
    let alias = Option::<yog_api::ObjectLease>::from_bytes(&reply)
        .flatten()
        .unwrap();
    let forged = yog_api::ObjectLease {
        contract: "Test.Other".into(),
        ..reference.clone()
    };
    let (st, reply) = invoke(retain, &forged.to_bytes());
    assert_eq!(st, status::OK);
    assert_eq!(
        Option::<yog_api::ObjectLease>::from_bytes(&reply),
        Some(None)
    );
    let (st, reply) = invoke(release, &forged.to_bytes());
    assert_eq!(st, status::OK);
    assert_eq!(bool::from_bytes(&reply), Some(false));
    assert_eq!(invoke(retain, &[]).0, status::BAD_PAYLOAD);
    assert_eq!(invoke(release, &[]).0, status::BAD_PAYLOAD);
    assert_eq!(SPACES.load(Ordering::SeqCst), 1);
    let (st, reply) = invoke(release, &reference.to_bytes());
    assert_eq!(st, status::OK);
    assert_eq!(bool::from_bytes(&reply), Some(true));
    let (st, reply) = invoke(release, &reference.to_bytes());
    assert_eq!(st, status::OK);
    assert_eq!(bool::from_bytes(&reply), Some(false));
    assert_eq!(OBJECT_DROPPED.load(Ordering::SeqCst), 0);
    assert!(
        objects
            .with(&alias, "Test.IObject", |_: &Object| ())
            .is_some()
    );

    let address =
        yog_api::yog_ids::object_method_address("test", OBJECT_CONTRACT, OBJECT_MEMBER).unwrap();
    let path = address.split_once(':').unwrap().1;
    let request = |reference: &yog_api::ObjectLease, args: i64| {
        yog_api::ObjectCall {
            reference: reference.clone(),
            args,
        }
        .to_bytes()
    };
    assert_eq!(invoke(path, &[]).0, status::BAD_PAYLOAD);
    assert_eq!(invoke(path, &request(&forged, 3)).0, status::NO_HANDLER);
    assert_eq!(invoke(path, &request(&reference, 3)).0, status::NO_HANDLER);
    let (st, frame) = invoke(path, &request(&alias, -1));
    assert_eq!(st, status::OK);
    assert_eq!(Option::<i64>::from_bytes(&frame), Some(None));
    assert_eq!(invoke(path, &request(&alias, -2)).0, status::FAILED);
    let owned = objects.retain(&alias).unwrap();
    let proxy = yog_api::RemoteObjectLease::adopt_provider("test", owned).unwrap();
    assert_eq!(
        proxy.call_method::<_, Option<i64>>("test", OBJECT_MEMBER, i64::MAX),
        Some(Some(-2))
    );
    assert_eq!(
        proxy.call_method::<_, Option<i64>>("test", OBJECT_MEMBER, -1_i64),
        Some(None)
    );
    assert_eq!(
        proxy.call_method::<_, Option<i64>>("other", OBJECT_MEMBER, 3_i64),
        None
    );
    assert_eq!(
        proxy.call_method::<_, Option<i64>>("test", "Other(i64):i64?", 3_i64),
        None
    );
    let viewed = proxy.retain_view("test", "Test.IView").unwrap();
    assert_eq!(
        viewed.reference().unwrap().object,
        proxy.reference().unwrap().object
    );
    assert_ne!(
        viewed.reference().unwrap().lease,
        proxy.reference().unwrap().lease
    );
    assert!(proxy.retain_view("test", "Test.Other").is_none());
    assert!(proxy.retain_view("other", "Test.IView").is_none());
    proxy.close();
    assert!(proxy.retain_view("test", "Test.IView").is_none());
    assert!(viewed.reference().is_some());
    let restored = viewed.retain_view("test", OBJECT_CONTRACT).unwrap();
    assert_eq!(
        restored.call_method::<_, Option<i64>>("test", OBJECT_MEMBER, 21_i64),
        Some(Some(42))
    );
    viewed.close();
    restored.close();
    assert_eq!(
        proxy.call_method::<_, Option<i64>>("test", OBJECT_MEMBER, 3_i64),
        None
    );

    bound_objects::exercise();
    // A partial registration deliberately stops before export_mod publishes
    // ordinary function exports. Test factory transfer after a valid setup.
    if case != "panic" {
        bound_objects::exercise_factory();
    }

    let transferred = |id| yog_api::ObjectLease {
        space: 88,
        object: 7,
        lease: id,
        contract: "Remote.IExample".into(),
    };
    let remote = yog_api::RemoteObjectLease::adopt_provider("remote", transferred(1)).unwrap();
    let share = remote.clone();
    drop(remote);
    assert!(REMOTE_RELEASED.lock().unwrap().is_empty());
    drop(share);
    assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1]);

    let sender = yog_api::ObjectInstance::remote(
        yog_api::RemoteObject::adopt("remote", transferred(3)).unwrap(),
    );
    let guard = sender.argument("Remote.IExample").unwrap();
    let wire = yog_api::ObjectArgument::from_bytes(&guard.wire().unwrap().to_bytes()).unwrap();
    assert_eq!(wire.reference.lease, 3);
    let receiver = yog_api::ObjectInstance::receive_argument(&wire, "Remote.IExample").unwrap();
    assert!(sender.same_instance(&receiver));
    assert_eq!(
        receiver.remote_owner().unwrap().reference().unwrap().lease,
        4
    );
    assert!(yog_api::ObjectInstance::receive_argument(&wire, "Remote.Other").is_none());
    drop(sender);
    assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1]);
    drop(guard);
    assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1, 3]);
    assert!(yog_api::ObjectInstance::receive_argument(&wire, "Remote.IExample").is_none());
    assert_eq!(
        receiver.remote_owner().unwrap().reference().unwrap().lease,
        4
    );
    drop(receiver);
    assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1, 3, 4]);
    let remote = yog_api::RemoteObjectLease::adopt_provider("remote", transferred(2)).unwrap();

    // The host removes every pointer before teardown: it won't call them
    // after this point. User shutdown runs before the SDK drops captures.
    PROVIDERS.lock().unwrap().take();
    EVENTS.lock().unwrap().clear();
    assert_eq!(unsafe { yog_mod_teardown() }, case != "pin");
    assert_eq!(STOPPED.load(Ordering::SeqCst), 1);
    assert_eq!(
        OBJECT_DROPPED.load(Ordering::SeqCst),
        if case == "pin" { 0 } else { 1 }
    );
    if case != "pin" {
        assert!(remote.reference().is_none());
        assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1, 3, 4, 2]);
        drop(remote);
        assert_eq!(*REMOTE_RELEASED.lock().unwrap(), [1, 3, 4, 2]);
        assert!(
            objects
                .with(&alias, "Test.IObject", |_: &Object| ())
                .is_none()
        );
    }
    assert_eq!(
        DROPPED.load(Ordering::SeqCst),
        if case == "pin" { 4 } else { 9 }
    );
    assert!(!unsafe { yog_mod_teardown() });
    assert_eq!(STOPPED.load(Ordering::SeqCst), 1);
}
