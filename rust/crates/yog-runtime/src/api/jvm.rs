//! The bus for Java mods with a real JVM (`dev.yog.api.YogBus`): a Java
//! record packs to the bytes the generated (Rust-shaped) record does; a
//! provider answers a call, a listener changes an event, a pre-listener
//! cancels one, a generated typed `on` hears its event — all through the
//! router. Needs a JDK: `cargo test -p yog-runtime api_jvm -- --ignored`.

use std::path::{Path, PathBuf};

use jni::objects::JString;
use jni::{Env, jni_sig, jni_str, strings::JNIString};

const PROBE: &jni::strings::JNIStr = jni_str!("dev/yog/api/ApiProbe");

fn string(env: &mut Env, method: &str) -> String {
    let out = env
        .call_static_method(
            PROBE,
            JNIString::new(method),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )
        .and_then(|v| v.l());
    if env.exception_check() {
        env.exception_describe();
    }
    JString::cast_local(env, out.unwrap())
        .unwrap()
        .mutf8_chars(env)
        .unwrap()
        .into()
}

#[test]
#[ignore = "needs a JDK; run with --ignored"]
fn java_mods_on_the_bus() {
    let Some(jvm) = crate::testing::jvm_shared::shared() else {
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources: Vec<PathBuf> = [
        "YogNames.java",
        "YogBus.java",
        "YogMessage.java",
        "YogAtoms.java",
        "bus/YogTypes.java",
        "bus/YogEvents.java",
        "data/YogJava.java",
        "data/YogData.java",
        "data/YogFrame.java",
        "util/YogNativeRuntime.java",
        "api/YogBus.java",
        "api/YogRecordFrames.java",
    ]
    .map(crate::testing::host_sources::host_source)
    .into_iter()
    .chain([
        root.join("tests/java/dev/yog/YogLog.java"),
        root.join("tests/java/dev/yog/YogPlatform.java"),
        root.join("tests/java/dev/yog/api/ApiProbe.java"),
    ])
    .collect();
    assert!(jvm.compile(&sources), "javac failed");
    let _ = crate::globals::JAVA_VM.set(jvm.vm.clone());
    jvm.vm
        .attach_current_thread(|env| {
            crate::bus::jvm_support::register_natives(env).unwrap();
            assert_eq!(
                string(env, "sameFrame"),
                "true,true",
                "a record is the generated record's frame"
            );
            assert_eq!(string(env, "roundTrip"), "42,2x!,true,false,101");
            Ok::<_, jni::errors::Error>(())
        })
        .unwrap();
}

/// A `.yog`'s yimage handed to the game as PNG through the wrapped pack
/// (`YogImagePack`): read by path and by listing, a real PNG left alone.
#[test]
#[ignore = "needs a JDK; run with --ignored"]
fn a_packs_yimages_are_read_as_pngs() {
    let Some(jvm) = crate::testing::jvm_shared::shared() else {
        return;
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources: Vec<PathBuf> = [
        "YogNames.java",
        "YogBus.java",
        "YogMessage.java",
        "YogAtoms.java",
        "bus/YogTypes.java",
        "bus/YogServices.java",
        "data/YogJava.java",
        "data/YogData.java",
        "data/YogFrame.java",
        "util/YogNativeRuntime.java",
        "util/YogImagePack.java",
        "api/YogBus.java",
        "api/YogRecordFrames.java",
    ]
    .map(crate::testing::host_sources::host_source)
    .into_iter()
    .chain([
        root.join("tests/java/dev/yog/YogLog.java"),
        root.join("tests/java/dev/yog/YogPlatform.java"),
        root.join("tests/java/dev/yog/YogHostServices.java"),
        root.join("tests/java/net/fakegame/FakePack.java"),
        root.join("tests/java/dev/yog/util/ImageProbe.java"),
    ])
    .collect();
    assert!(jvm.compile(&sources), "javac failed");
    let _ = crate::globals::JAVA_VM.set(jvm.vm.clone());
    jvm.vm
        .attach_current_thread(|env| {
            crate::bus::jvm_support::register_natives(env).unwrap();
            crate::bus::own::register();
            let img = yog_media::image::Image {
                width: 2,
                height: 2,
                rgba: [[1, 2, 3, 255], [9, 9, 9, 255]].repeat(2).concat(),
            };
            let yimage = env
                .byte_array_from_slice(&yog_media::yimage::encode(&img).unwrap())
                .unwrap();
            let png = env
                .byte_array_from_slice(&yog_media::image::encode_png(&img).unwrap())
                .unwrap();
            let out = env
                .call_static_method(
                    jni_str!("dev/yog/util/ImageProbe"),
                    jni_str!("run"),
                    jni_sig!("([B[B)Ljava/lang/String;"),
                    &[(&yimage).into(), (&png).into()],
                )
                .and_then(|v| v.l());
            if env.exception_check() {
                env.exception_describe();
            }
            let out: String = JString::cast_local(env, out.unwrap())
                .unwrap()
                .mutf8_chars(env)
                .unwrap()
                .into();
            assert_eq!(out, "true,true,[true],true");
            Ok::<_, jni::errors::Error>(())
        })
        .unwrap();
}
