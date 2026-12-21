//! Calls from Rust into the host's `dev.yog.*` static methods.
//!
//! `Env::call_static_method` looks the class and method up by name and
//! re-parses the signature on every call — several JNI round-trips per
//! `drawRect`. [`jcall!`] instead gives each call site its own
//! [`StaticMethod`], which resolves once (class pinned by a global ref) and
//! then calls straight through the cached method id. The JNI signature is
//! derived from the argument kinds and the expected return type, so the two
//! cannot drift apart.
//!
//! Self-contained (only `jni` and `yog-abi`) so the JVM benchmark can include
//! it as-is.

use std::sync::OnceLock;

use jni::Env;
use jni::objects::{Global, JClass, JObject, JStaticMethodID, JString, JValueOwned};
use jni::signature::RuntimeMethodSignature;
use jni::signature::{Primitive, ReturnType};
use jni::strings::JNIStr;
use jni::sys::jvalue;
use yog_abi::YogStr;

/// Most parameters any bridge method takes (`NativeDraw.drawImage`: 12).
const MAX_ARGS: usize = 16;

/// One argument of a bridge call.
#[derive(Clone, Copy)]
pub(crate) enum JArg<'a> {
    /// `String` (copied into a fresh Java string for the call).
    S(YogStr),
    F(f32),
    I(i32),
    Z(bool),
    /// `byte[]` (copied into a fresh Java array for the call).
    Bytes(&'a [u8]),
}

impl JArg<'_> {
    fn descriptor(&self) -> &'static str {
        match self {
            JArg::S(_) => "Ljava/lang/String;",
            JArg::F(_) => "F",
            JArg::I(_) => "I",
            JArg::Z(_) => "Z",
            JArg::Bytes(_) => "[B",
        }
    }
}

/// A Java return type a bridge call can produce.
pub(crate) trait FromJava: Sized {
    const DESCRIPTOR: &'static str;
    const RETURN: ReturnType;
    fn from_java<'local>(env: &mut Env<'local>, value: JValueOwned<'local>) -> Option<Self>;
}

macro_rules! primitive_return {
    ($($ty:ty => $desc:literal, $prim:ident, $get:ident;)*) => {$(
        impl FromJava for $ty {
            const DESCRIPTOR: &'static str = $desc;
            const RETURN: ReturnType = ReturnType::Primitive(Primitive::$prim);
            fn from_java<'local>(_: &mut Env<'local>, value: JValueOwned<'local>) -> Option<Self> {
                value.$get().ok()
            }
        }
    )*};
}

primitive_return! {
    () => "V", Void, v;
    bool => "Z", Boolean, z;
    i32 => "I", Int, i;
    i64 => "J", Long, j;
    f32 => "F", Float, f;
    f64 => "D", Double, d;
}

/// A Java `String`; `null` maps to `None`.
impl FromJava for String {
    const DESCRIPTOR: &'static str = "Ljava/lang/String;";
    const RETURN: ReturnType = ReturnType::Object;
    fn from_java<'local>(env: &mut Env<'local>, value: JValueOwned<'local>) -> Option<Self> {
        let obj = value.l().ok()?;
        if obj.as_raw().is_null() {
            return None;
        }
        // Safety: the resolved method descriptor guarantees a String; consume
        // the local reference without an additional JNI type check.
        let s = unsafe { JString::from_raw(env, obj.into_raw()) };
        let out = s.mutf8_chars(env).ok().map(String::from);
        env.delete_local_ref(s);
        out
    }
}

/// A Java `byte[]`; `null` maps to `None`.
impl FromJava for Vec<u8> {
    const DESCRIPTOR: &'static str = "[B";
    const RETURN: ReturnType = ReturnType::Array;
    fn from_java<'local>(env: &mut Env<'local>, value: JValueOwned<'local>) -> Option<Self> {
        let obj = value.l().ok()?;
        if obj.as_raw().is_null() {
            return None;
        }
        // Safety: the resolved method descriptor guarantees byte[].
        let arr = unsafe { jni::objects::JByteArray::from_raw(env, obj.into_raw()) };
        let out = env.convert_byte_array(&arr).ok();
        env.delete_local_ref(arr);
        out
    }
}

/// A static method of a host class, resolved on first use.
pub(crate) struct StaticMethod {
    class: &'static JNIStr,
    name: &'static JNIStr,
    resolved: OnceLock<(Global<JClass<'static>>, JStaticMethodID)>,
    /// A failure of this call site was logged (once is enough to see it).
    reported: std::sync::atomic::AtomicBool,
}

impl StaticMethod {
    pub(crate) const fn new(class: &'static JNIStr, name: &'static JNIStr) -> Self {
        Self {
            class,
            name,
            resolved: OnceLock::new(),
            reported: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Failures are not cached: a lookup can fail on a thread whose class
    /// loader doesn't see the host classes and succeed on the next one.
    fn resolve<R: FromJava>(
        &self,
        env: &mut Env,
        args: &[JArg],
    ) -> Option<&(Global<JClass<'static>>, JStaticMethodID)> {
        if let Some(r) = self.resolved.get() {
            return Some(r);
        }
        let mut sig = String::from("(");
        for a in args {
            sig.push_str(a.descriptor());
        }
        sig.push(')');
        sig.push_str(R::DESCRIPTOR);
        let class = env.find_class(self.class).ok()?;
        let signature = RuntimeMethodSignature::from_str(sig).ok()?;
        let id = env
            .get_static_method_id(&class, self.name, signature.method_signature())
            .ok()?;
        let global = env.new_global_ref(&class).ok()?;
        env.delete_local_ref(class);
        Some(self.resolved.get_or_init(|| (global, id)))
    }

    /// Calls the method; `None` if it can't be resolved, an argument can't
    /// be converted, or it threw (the exception is cleared).
    ///
    /// # Safety
    /// Every `JArg::S` must hold valid UTF-8, and a call site must always
    /// pass the same argument kinds and expect the same `R` (the resolved
    /// signature is cached per site).
    pub(crate) unsafe fn call<R: FromJava>(&self, env: &mut Env, args: &[JArg]) -> Option<R> {
        unsafe {
            assert!(args.len() <= MAX_ARGS, "{}: too many arguments", self.name);
            let result = self.invoke::<R>(env, args);
            if result.is_none() && env.exception_check() {
                // The first throw of each method goes to the game log with
                // its stack trace — a host bug, otherwise only a silent
                // `false`/`None` to the mod.
                if !self
                    .reported
                    .swap(true, std::sync::atomic::Ordering::Relaxed)
                {
                    yog_logging::error!(
                        "host method {}.{} threw (later throws aren't logged):",
                        self.class,
                        self.name
                    );
                    env.exception_describe();
                }
                env.exception_clear();
            }
            result
        }
    }

    unsafe fn invoke<R: FromJava>(&self, env: &mut Env, args: &[JArg]) -> Option<R> {
        unsafe {
            let (class, id) = self.resolve::<R>(env, args)?;
            let mut values = [jvalue { j: 0 }; MAX_ARGS];
            let mut locals: [Option<JObject>; MAX_ARGS] = Default::default();
            let mut converted = true;
            for (i, a) in args.iter().enumerate() {
                values[i] = match *a {
                    JArg::S(s) => match env.new_string(s.as_str()) {
                        Ok(js) => {
                            let raw = js.as_raw();
                            locals[i] = Some(js.into());
                            jvalue { l: raw }
                        }
                        Err(_) => {
                            converted = false;
                            break;
                        }
                    },
                    JArg::Bytes(b) => match env.byte_array_from_slice(b) {
                        Ok(arr) => {
                            let raw = arr.as_raw();
                            locals[i] = Some(arr.into());
                            jvalue { l: raw }
                        }
                        Err(_) => {
                            converted = false;
                            break;
                        }
                    },
                    JArg::F(f) => jvalue { f },
                    JArg::I(i) => jvalue { i },
                    JArg::Z(z) => jvalue { z },
                };
            }
            let result = if converted {
                let class = &**class;
                env.call_static_method_unchecked(class, *id, R::RETURN, &values[..args.len()])
                    .ok()
                    .and_then(|v| R::from_java(env, v))
            } else {
                None
            };
            // Free the argument copies now: a render pass can make thousands of
            // these calls inside one native frame.
            for obj in locals.into_iter().flatten() {
                env.delete_local_ref(obj);
            }
            result
        }
    }
}

/// Calls `<class>.<name>(args...)` on `env`, returning `Option<R>` (`R`
/// inferred: `()`, `bool`, `i32`, `i64`, `f32`, `f64` or `String`).
///
/// Each argument is written as its [`JArg`] variant: `S(..)`, `F(..)`,
/// `I(..)`, `Z(..)`, `Bytes(..)`.
macro_rules! jcall {
    ($env:expr_2021, $class:literal, $name:literal, [$($kind:ident($arg:expr_2021)),* $(,)?]) => {{
        static METHOD: $crate::jcall::StaticMethod =
            $crate::jcall::StaticMethod::new(jni::jni_str!($class), jni::jni_str!($name));
        METHOD.call($env, &[$($crate::jcall::JArg::$kind($arg)),*])
    }};
}
pub(crate) use jcall;
