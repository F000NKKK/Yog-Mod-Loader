//! The bus's Java side: `dev.yog.YogBus`'s natives (Java resolves, provides,
//! listens, calls and emits) and running a Java handler. A Java reply is the
//! status byte, then the reply's bytes.

use jni::objects::{JByteArray, JClass, JIntArray, JString};
use jni::sys::{jboolean, jbyteArray, jint, jobject};
use jni::{Env, EnvUnowned};
use yog_abi::{YogReply, YogStatus, status};

use super::{Handler, ROUTER};
use crate::jni::call::jcall;

/// A Java reply's status byte before its bytes (the way a call too big for
/// the arena goes).
const STATUS_LEN: usize = 1;

/// Runs Java handler `handler`: through this thread's arena, or — a payload
/// too big for it — as a `byte[]`.
pub(super) fn run(handler: i32, payload: &[u8], reply: &YogReply) -> YogStatus {
    crate::jni::util::with_attached_env(|env| {
        if let Some(st) = super::arena::run_java(env, handler, payload, reply) {
            return st;
        }
        let answer: Option<Vec<u8>> = unsafe {
            jcall!(
                env,
                "dev/yog/YogBus",
                "handle",
                [I(handler), Bytes(payload)]
            )
        };
        match answer {
            Some(r) if r.len() >= STATUS_LEN => {
                unsafe { YogReply::send(reply, &r[STATUS_LEN..]) };
                YogStatus::from(r[0])
            }
            _ => status::FAILED,
        }
    })
    .unwrap_or(status::NO_HANDLER)
}

/// `status` and `reply` as a Java reply.
fn java_reply(env: &mut Env, st: YogStatus, reply: &[u8]) -> jbyteArray {
    let mut out = Vec::with_capacity(STATUS_LEN + reply.len());
    out.push(u8::try_from(st).unwrap_or(u8::MAX));
    out.extend_from_slice(reply);
    env.byte_array_from_slice(&out)
        .map_or(std::ptr::null_mut(), |a| a.into_raw())
}

fn bytes(env: &mut Env, payload: &JByteArray) -> Vec<u8> {
    env.convert_byte_array(payload).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeResolve<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    address: JString<'l>,
) -> jint {
    crate::jni::util::with_native_env(env, "nativeResolve", 0, |env| {
        let name: String = address.try_to_string(env).unwrap_or_default();
        ROUTER.resolve(&name) as jint
    })
}

/// `name`'s atom (`YogAtoms`): the process's table, shared with every mod.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogAtoms_nativeAtom<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    name: JString<'l>,
) -> jint {
    crate::jni::util::with_native_env(env, "nativeAtom", 0, |env| {
        let name: String = name.try_to_string(env).unwrap_or_default();
        yog_data::atom::local::intern(&name) as jint
    })
}

/// Atom `n`'s name; null when there's none.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogAtoms_nativeAtomName<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    n: jint,
) -> jobject {
    crate::jni::util::with_native_env(env, "nativeAtomName", std::ptr::null_mut(), |env| {
        let Some(name) = u32::try_from(n).ok().and_then(yog_data::atom::local::name) else {
            return std::ptr::null_mut();
        };
        env.new_string(name)
            .map_or(std::ptr::null_mut(), |s| s.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeProvide<'l>(
    _env: EnvUnowned<'l>,
    _class: JClass<'l>,
    address: jint,
    handler: jint,
) -> jboolean {
    crate::jni::util::guarded("nativeProvide", false, || {
        ROUTER.provide(address as u32, Handler::Java(handler))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeOn<'l>(
    _env: EnvUnowned<'l>,
    _class: JClass<'l>,
    event: jint,
    priority: jint,
    handler: jint,
) {
    crate::jni::util::guard("nativeOn", || {
        ROUTER.on(event as u32, priority, Handler::Java(handler));
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeOff<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    handlers: JIntArray<'l>,
) {
    crate::jni::util::with_native_env(env, "nativeOff", (), |env| {
        let Ok(len) = handlers.len(env) else {
            return;
        };
        let mut ids = vec![0; len];
        if handlers.get_region(env, 0, &mut ids).is_ok() {
            ROUTER.drop_java(&ids);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeCall<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    to: jint,
    payload: JByteArray<'l>,
) -> jbyteArray {
    crate::jni::util::with_native_env(env, "nativeCall", std::ptr::null_mut(), |env| {
        let payload = bytes(env, &payload);
        let (st, reply) = ROUTER.call_vec(to as u32, &payload, run);
        java_reply(env, st, &reply)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeEmit<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    event: jint,
    payload: JByteArray<'l>,
) -> jbyteArray {
    crate::jni::util::with_native_env(env, "nativeEmit", std::ptr::null_mut(), |env| {
        let payload = bytes(env, &payload);
        let mut reply = Vec::new();
        let st = ROUTER.emit(event as u32, &payload, &YogReply::to_vec(&mut reply), run);
        java_reply(env, st, &reply)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_YogBus_nativeHeard<'l>(
    _env: EnvUnowned<'l>,
    _class: JClass<'l>,
    event: jint,
) -> jboolean {
    crate::jni::util::guarded("nativeHeard", false, || ROUTER.heard(event as u32))
}
