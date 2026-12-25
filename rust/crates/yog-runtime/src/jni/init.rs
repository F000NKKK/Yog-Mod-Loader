//! JNI: the runtime's start (`nativeInit`).
use crate::api::client::client_advancement_done;
use crate::api::client::client_tag_items;
use crate::globals::API_TABLE;
use crate::globals::JAVA_VM;
use crate::jni::util::guarded;
use crate::logging::host_log;
use crate::mods::loading::load_mods;
use jni::EnvUnowned;
use jni::objects::JClass;
use jni::objects::JString;
use std::path::Path;
use yog_abi::YogApi;

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_yog_NativeBridge_nativeInit<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    mods_dir: JString<'l>,
) {
    crate::jni::util::with_native_env(env, "nativeInit", (), |env| {
        if let Ok(vm) = env.get_java_vm() {
            let _ = JAVA_VM.set(vm);
        }
        // From here on the runtime's records go to the game's log.
        yog_logging::set_forwarder(host_log);

        let dir = mods_dir.try_to_string(env).unwrap_or_default();

        let api: &'static YogApi = &API_TABLE;
        crate::bus::register_duties();
        crate::bus::install_caller();

        // A book's entries an advancement unlocks wait for this client's player to have it.
        yog_book::set_unlocked(client_advancement_done);
        // A book's recipe shows a tag's items in turn.
        yog_book::set_tag_items(client_tag_items);

        let result = guarded(
            "mod loading",
            Err("Yog mod loading panicked".to_owned()),
            || load_mods(Path::new(&dir), api),
        );
        if let Err(error) = result {
            yog_logging::error!("{error}");
            let _ = env.throw_new(
                jni::jni_str!("java/lang/IllegalStateException"),
                jni::strings::JNIString::from(error),
            );
            return;
        }

        #[cfg(feature = "dev")]
        crate::mods::control_socket::start_if_requested();

        yog_logging::info!("runtime initialised — the gate is open.");
    });
}
