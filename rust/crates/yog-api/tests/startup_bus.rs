//! Exercise the real mod initialization and typed action on a host with
//! deliberately different atom IDs from a mod's private default table.
use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use yog_abi::{
    ABI_VERSION, YogApi, YogBus, YogBytes, YogGfxApi, YogHandlerFn, YogReply, YogStatus, YogStr,
    status,
};
use yog_api::event::{block, log};
use yog_api::{BlockPos, Event, Message, Registry, Service};

const LOG: u32 = 4097;
const POWER: u32 = 4098;
static LAST_LOG: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn atom(_: *mut c_void, name: YogStr) -> u32 {
    match unsafe { name.as_str() } {
        n if n == log::Record::ADDRESS => LOG,
        n if n == block::RedstonePower::ADDRESS => POWER,
        _ => 4099,
    }
}
unsafe extern "C" fn atom_name(_: *mut c_void, number: u32) -> YogStr {
    match number {
        LOG => YogStr::from_str(log::Record::ADDRESS),
        POWER => YogStr::from_str(block::RedstonePower::ADDRESS),
        _ => YogStr::EMPTY,
    }
}
unsafe extern "C" fn call(
    _: *mut c_void,
    address: u32,
    payload: YogBytes,
    reply: *const YogReply,
) -> YogStatus {
    if address != POWER {
        return status::NO_HANDLER;
    }
    let Some(request) = block::RedstonePower::from_bytes(unsafe { payload.as_slice() }) else {
        return status::BAD_PAYLOAD;
    };
    if request.pos != BlockPos::new(1, 2, 3) {
        return status::BAD_PAYLOAD;
    }
    unsafe { YogReply::send(reply, &Message::to_bytes(&Some(15u8))) };
    status::OK
}
unsafe extern "C" fn emit(
    _: *mut c_void,
    address: u32,
    _: YogBytes,
    _: *const YogReply,
) -> YogStatus {
    LAST_LOG.store(address, Ordering::Relaxed);
    status::OK
}
unsafe extern "C" fn on(_: *mut c_void, _: u32, _: i32, _: *mut c_void, _: YogHandlerFn) {}
unsafe extern "C" fn provide(_: *mut c_void, _: u32, _: *mut c_void, _: YogHandlerFn) -> YogStatus {
    status::OK
}
unsafe extern "C" fn provided(_: *mut c_void, _: u32) -> bool {
    false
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

#[test]
fn startup_logging_cannot_preempt_the_host_atom_table() {
    yog_api::info!("early log from mod constructor");
    let _registry = unsafe { Registry::from_raw(&API) };
    let power = block::redstone_power("minecraft:overworld", BlockPos::new(1, 2, 3));
    assert_eq!((LAST_LOG.load(Ordering::Relaxed), power), (LOG, Some(15)));
}
