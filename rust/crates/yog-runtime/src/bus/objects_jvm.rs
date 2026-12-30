//! Test live references over the actual native/JVM bus and loader allocator.

use std::path::{Path, PathBuf};

use jni::{jni_sig, jni_str};
use yog_abi::{YogStatus, status};
use yog_data::Schema;
use yog_event::Message;
use yog_event::bus::{ObjectLease, OpenObjectSpace};

use super::{ROUTER, java};

#[derive(Debug, PartialEq, Eq, Schema)]
struct Row {
    name: String,
    value: i64,
}

fn request(address: &str, value: &impl Schema) -> (YogStatus, Vec<u8>) {
    ROUTER.call_vec(ROUTER.resolve(address), &value.to_bytes(), java::run)
}

#[test]
#[ignore = "needs a JDK; run with --ignored"]
fn live_object_leases_cross_jvm_bus_and_retirement() {
    let jvm = crate::testing::jvm_shared::shared().expect("JDK required");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources: Vec<PathBuf> = [
        "YogBus.java",
        "YogMessage.java",
        "YogAtoms.java",
        "YogNames.java",
        "Generations.java",
        "api/YogObjectStore.java",
        "api/YogRemoteObjectLease.java",
        "bus/YogServices.java",
        "bus/YogTypes.java",
        "data/YogFrame.java",
        "data/YogData.java",
    ]
    .map(crate::testing::host_sources::host_source)
    .into_iter()
    .chain(["YogLog.java", "ObjectProbe.java"].map(|f| root.join("tests/java/dev/yog").join(f)))
    .collect();
    assert!(jvm.compile(&sources), "javac failed");
    let vm = &jvm.vm;
    let _ = crate::globals::JAVA_VM.set(vm.clone());
    super::describe::register();
    let retain = yog_ids::join("test", yog_ids::object_lease::RETAIN);
    let release = yog_ids::join("test", yog_ids::object_lease::RELEASE);
    let before = super::call(&OpenObjectSpace {}).flatten().unwrap();
    vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        super::jvm_support::register_natives(env)?;
        let register = |env: &mut jni::Env| {
            env.call_static_method(
                jni_str!("dev/yog/ObjectProbe"),
                jni_str!("register"),
                jni_sig!("()V"),
                &[],
            )
            .unwrap();
        };
        let retire = |env: &mut jni::Env| {
            env.call_static_method(
                jni_str!("dev/yog/ObjectProbe"),
                jni_str!("retire"),
                jni_sig!("()V"),
                &[],
            )
            .unwrap();
        };
        register(env);
        assert_eq!(
            ROUTER.call_vec(ROUTER.resolve(&retain), &[], java::run).0,
            status::BAD_PAYLOAD
        );
        assert_eq!(
            ROUTER.call_vec(ROUTER.resolve(&release), &[], java::run).0,
            status::BAD_PAYLOAD
        );
        let (st, frame) = request("test:object/open", &());
        assert_eq!(st, status::OK);
        let original = ObjectLease::from_bytes(&frame).unwrap();
        assert!(original.space > before);
        assert!(super::call(&OpenObjectSpace {}).flatten().unwrap() > original.space);
        let (st, frame) = request(&retain, &original);
        assert_eq!(st, status::OK);
        let alias = Option::<ObjectLease>::from_bytes(&frame).unwrap().unwrap();
        assert_eq!(alias.object, original.object);
        assert_ne!(alias.lease, original.lease);
        assert_eq!(alias.space, original.space);
        let (st, frame) = request("test:object/open", &());
        assert_eq!(st, status::OK);
        let reopened = ObjectLease::from_bytes(&frame).unwrap();
        assert_eq!(reopened.object, original.object);
        assert_ne!(reopened.lease, original.lease);
        let (st, frame) = request("test:object/view", &());
        assert_eq!(st, status::OK);
        let view = ObjectLease::from_bytes(&frame).unwrap();
        assert_eq!(view.object, original.object);
        assert_ne!(view.lease, original.lease);
        assert_ne!(view.contract, original.contract);
        let forged_view = ObjectLease {
            contract: view.contract.clone(),
            ..alias.clone()
        };
        assert_eq!(
            request("test:object/next-view", &forged_view).0,
            status::NO_HANDLER
        );
        assert_eq!(request("test:object/next", &view).0, status::NO_HANDLER);
        let (st, frame) = request("test:object/next-view", &view);
        assert_eq!(st, status::OK);
        assert_eq!(
            Row::from_bytes(&frame),
            Some(Row {
                name: "first".into(),
                value: i64::MIN
            })
        );
        let (_, frame) = request(&release, &alias);
        assert_eq!(bool::from_bytes(&frame), Some(true));
        let (_, frame) = request(&release, &alias);
        assert_eq!(bool::from_bytes(&frame), Some(false));
        assert_eq!(request("test:object/next", &alias).0, status::NO_HANDLER);
        for lease in [&reopened, &view] {
            let (_, frame) = request(&release, lease);
            assert_eq!(bool::from_bytes(&frame), Some(true));
        }
        let (st, frame) = request("test:object/next", &original);
        assert_eq!(st, status::OK);
        assert_eq!(
            Row::from_bytes(&frame),
            Some(Row {
                name: "second".into(),
                value: i64::MAX
            })
        );
        assert_eq!(request("test:object/next", &original).0, status::NO_HANDLER);
        let forged = ObjectLease {
            contract: "Probe.Other".into(),
            ..original.clone()
        };
        let (st, frame) = request(&retain, &forged);
        assert_eq!(st, status::OK);
        assert_eq!(Option::<ObjectLease>::from_bytes(&frame), Some(None));
        retire(env);
        assert_eq!(request(&retain, &original).0, status::NO_HANDLER);
        register(env);
        let (st, frame) = request("test:object/open", &());
        assert_eq!(st, status::OK);
        let new = ObjectLease::from_bytes(&frame).unwrap();
        assert_ne!(new.space, original.space);
        assert_eq!((new.object, new.lease), (original.object, original.lease));
        let (st, frame) = request(&retain, &original);
        assert_eq!(st, status::OK);
        assert_eq!(Option::<ObjectLease>::from_bytes(&frame), Some(None));
        assert_eq!(request("test:object/next", &new).0, status::OK);
        env.call_static_method(
            jni_str!("dev/yog/ObjectProbe"),
            jni_str!("consumerLifetime"),
            jni_sig!("()V"),
            &[],
        )
        .unwrap();
        retire(env);
        Ok(())
    })
    .unwrap();
}
