//! What the JVM test and the bus benchmark share: the natives a real
//! `YogBus.java` / `YogAtoms.java` bind to (a test binary isn't loaded as
//! the JNI library, so they're registered by hand), and the router reached
//! the way the host reaches it.

use std::os::raw::c_void;

use jni::{Env, NativeMethod, jni_str};
use yog_abi::YogHandlerFn;
#[cfg(feature = "bench")]
use yog_abi::{YogReply, YogStatus};

use super::{Handler, ROUTER, arena, java};

macro_rules! native {
    ($name:literal, $sig:literal, $f:path $(,)?) => {
        // SAFETY: the listed descriptor matches the corresponding JNI export.
        unsafe { NativeMethod::from_raw_parts(jni_str!($name), jni_str!($sig), $f as *mut c_void) }
    };
}

/// Binds `YogBus`'s and `YogAtoms`' natives to the runtime's functions.
pub fn register_natives(env: &mut Env) -> jni::errors::Result<()> {
    let bus = [
        native!(
            "nativeResolve",
            "(Ljava/lang/String;)I",
            java::Java_dev_yog_YogBus_nativeResolve,
        ),
        native!(
            "nativeCall",
            "(I[B)[B",
            java::Java_dev_yog_YogBus_nativeCall,
        ),
        native!(
            "nativeEmit",
            "(I[B)[B",
            java::Java_dev_yog_YogBus_nativeEmit,
        ),
        native!(
            "nativeProvide",
            "(II)Z",
            java::Java_dev_yog_YogBus_nativeProvide,
        ),
        native!("nativeOn", "(III)V", java::Java_dev_yog_YogBus_nativeOn,),
        native!("nativeOff", "([I)V", java::Java_dev_yog_YogBus_nativeOff,),
        native!("nativeHeard", "(I)Z", java::Java_dev_yog_YogBus_nativeHeard,),
        native!(
            "nativeArena",
            "()Ljava/nio/ByteBuffer;",
            arena::Java_dev_yog_YogBus_nativeArena,
        ),
        native!(
            "nativeCallAt",
            "(III)J",
            arena::Java_dev_yog_YogBus_nativeCallAt,
        ),
        native!(
            "nativeEmitAt",
            "(III)J",
            arena::Java_dev_yog_YogBus_nativeEmitAt,
        ),
        native!(
            "nativeTakeReply",
            "()[B",
            arena::Java_dev_yog_YogBus_nativeTakeReply,
        ),
    ];
    // SAFETY: each entry matches the Java native declaration.
    unsafe { env.register_native_methods(jni_str!("dev/yog/YogBus"), &bus) }?;
    let atoms = [
        native!(
            "nativeAtom",
            "(Ljava/lang/String;)I",
            java::Java_dev_yog_YogAtoms_nativeAtom,
        ),
        native!(
            "nativeAtomName",
            "(I)Ljava/lang/String;",
            java::Java_dev_yog_YogAtoms_nativeAtomName,
        ),
    ];
    // SAFETY: each entry matches the Java native declaration.
    unsafe { env.register_native_methods(jni_str!("dev/yog/YogAtoms"), &atoms) }
}

#[cfg(feature = "bench")]
pub fn resolve(name: &str) -> u32 {
    ROUTER.resolve(name)
}

/// Calls `to` as a mod does — Java handlers through the arena — its reply into `reply`.
#[cfg(feature = "bench")]
pub fn call(to: u32, payload: &[u8], reply: &mut Vec<u8>) -> YogStatus {
    reply.clear();
    ROUTER.call(to, payload, &YogReply::to_vec(reply), java::run)
}

/// Makes the native `f` answer `address`.
pub fn provide_native(address: &str, f: YogHandlerFn) {
    ROUTER.provide(
        ROUTER.resolve(address),
        Handler::Native {
            owner: None,
            ud: 0,
            f,
        },
    );
}
