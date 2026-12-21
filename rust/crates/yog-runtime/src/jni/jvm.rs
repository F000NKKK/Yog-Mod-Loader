//! JNI 0.22 runtime regressions that need only a real JRE, not javac.

use std::{ffi::c_void, path::Path};

use jni::{
    Env, EnvUnowned, JValue, NativeMethod, jni_sig, jni_str,
    objects::{JClass, JClassLoader, JString},
    sys::{jboolean, jint, jstring},
};
use yog_abi::YogStr;

use super::util::with_native_env;

extern "system" fn probe(env: EnvUnowned<'_>, _: JClass<'_>, succeed: jboolean) -> jint {
    with_native_env(env, "test_probe", -1, |env| {
        assert!(succeed, "test panic inside native method");
        env.call_static_method(
            jni_str!("java/lang/Integer"),
            jni_str!("sum"),
            jni_sig!("(II)I"),
            &[JValue::Int(4), JValue::Int(2)],
        )
        .unwrap()
        .i()
        .unwrap()
    })
}

extern "system" fn probe_string(env: EnvUnowned<'_>, _: JClass<'_>) -> jstring {
    with_native_env(env, "test_string", std::ptr::null_mut(), |env| {
        env.new_string("native 🦀").unwrap().into_raw()
    })
}

extern "system" fn probe_throw(env: EnvUnowned<'_>, _: JClass<'_>) -> jint {
    with_native_env(env, "test_throw", -1, |env| {
        let _ = env.throw_new(
            jni_str!("java/lang/IllegalArgumentException"),
            jni_str!("native throw"),
        );
        -1
    })
}

/// A Java 8 class with public static native methods.
/// No method bytecode or javac is necessary to test the JNI boundary.
fn probe_class() -> Vec<u8> {
    let mut bytes = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 52, 0, 11];
    for (name, class_index) in [
        ("YogNativeProbe", Some(1u8)),
        ("java/lang/Object", Some(3)),
        ("probe", None),
        ("(Z)I", None),
        ("probeString", None),
        ("()Ljava/lang/String;", None),
        ("probeThrow", None),
        ("()I", None),
    ] {
        bytes.extend([1, 0, name.len() as u8]);
        bytes.extend(name.as_bytes());
        if let Some(index) = class_index {
            bytes.extend([7, 0, index]);
        }
    }
    bytes.extend([
        0, 0x21, // public, super
        0, 2, 0, 4, // this class, super class
        0, 0, 0, 0, // no interfaces or fields
        0, 3, // three methods
        1, 9, // public static native
        0, 5, 0, 6, 0, 0, // name, descriptor, no attributes
        1, 9, 0, 7, 0, 8, 0, 0, 1, 9, 0, 9, 0, 10, 0, 0, 0, 0, // no class attributes
    ]);
    bytes
}

fn native_callback(env: &mut Env<'_>) {
    let class = env
        .define_class(
            Some(jni_str!("YogNativeProbe")),
            JClassLoader::null(),
            &probe_class(),
        )
        .unwrap();
    // SAFETY: the C calling convention and JNI argument and return types
    // above are exactly the generated class file's static native signature.
    let methods = unsafe {
        [
            NativeMethod::from_raw_parts(jni_str!("probe"), jni_str!("(Z)I"), probe as *mut c_void),
            NativeMethod::from_raw_parts(
                jni_str!("probeString"),
                jni_str!("()Ljava/lang/String;"),
                probe_string as *mut c_void,
            ),
            NativeMethod::from_raw_parts(
                jni_str!("probeThrow"),
                jni_str!("()I"),
                probe_throw as *mut c_void,
            ),
        ]
    };
    unsafe { env.register_native_methods(&class, &methods) }.unwrap();
    let value = env
        .call_static_method(
            &class,
            jni_str!("probeString"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )
        .unwrap()
        .l()
        .unwrap();
    let text = JString::cast_local(env, value)
        .unwrap()
        .try_to_string(env)
        .unwrap();
    assert_eq!(text, "native 🦀");
    // A native callback's original Java exception must survive the wrapper.
    let thrown = env.call_static_method(&class, jni_str!("probeThrow"), jni_sig!("()I"), &[]);
    assert!(matches!(thrown, Err(jni::errors::Error::JavaException)));
    assert!(env.exception_check());
    env.exception_clear();
    for (succeed, expected) in [(true, 6), (false, -1), (true, 6)] {
        let value = env
            .call_static_method(
                &class,
                jni_str!("probe"),
                jni_sig!("(Z)I"),
                &[JValue::Bool(succeed)],
            )
            .unwrap()
            .i()
            .unwrap();
        assert_eq!(value, expected);
        assert!(!env.exception_check());
    }
}

fn cached_bridge(env: &mut Env<'_>) {
    // SAFETY: each call site uses a fixed descriptor and valid arguments.
    unsafe {
        let input = YogStr::from_str("42");
        for _ in 0..128 {
            let number: Option<i32> =
                crate::jcall::jcall!(env, "java/lang/Integer", "parseInt", [S(input)]);
            assert_eq!(number, Some(42));
        }
        let text: Option<String> =
            crate::jcall::jcall!(env, "java/lang/String", "valueOf", [I(42)]);
        assert_eq!(text.as_deref(), Some("42"));
        let bytes: Option<Vec<u8>> = crate::jcall::jcall!(
            env,
            "java/util/Arrays",
            "copyOf",
            [Bytes(&[1, 0, 255]), I(4)]
        );
        assert_eq!(bytes.as_deref(), Some([1, 0, 255, 0].as_slice()));
        let truth: Option<bool> = crate::jcall::jcall!(
            env,
            "java/lang/Boolean",
            "parseBoolean",
            [S(YogStr::from_str("true"))]
        );
        assert_eq!(truth, Some(true));
        let bad: Option<i32> = crate::jcall::jcall!(
            env,
            "java/lang/Integer",
            "parseInt",
            [S(YogStr::from_str("not a number"))]
        );
        assert_eq!(bad, None);
        assert!(!env.exception_check());
        let again: Option<i32> =
            crate::jcall::jcall!(env, "java/lang/Integer", "parseInt", [S(input)]);
        assert_eq!(again, Some(42));
    }
}

#[test]
#[ignore = "requires a JRE; explicitly run with --ignored"]
fn cached_calls_and_native_callback_on_real_jvm() {
    // Match the shared JDK-based tests when they have already started a JVM.
    let vm = if let Some(shared) = crate::testing::jvm_shared::shared() {
        shared.vm.clone()
    } else {
        jni::JavaVM::singleton().unwrap_or_else(|_| {
            let home = crate::testing::jvm::runtime_home().expect("installed JRE required");
            crate::testing::jvm::start(&home, Path::new("."))
        })
    };
    vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        cached_bridge(env);
        native_callback(env);
        Ok(())
    })
    .unwrap();
}
