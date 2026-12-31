//! Test live references over the actual native/JVM bus and loader allocator.

use std::path::{Path, PathBuf};

use jni::{jni_sig, jni_str};
use yog_abi::{YogStatus, status};
use yog_data::Schema;
use yog_event::Message;
use yog_event::bus::{ObjectArgument, ObjectLease, OpenObjectSpace};

use super::{ROUTER, java};

#[derive(Debug, PartialEq, Eq, Schema)]
struct Row {
    name: String,
    value: i64,
}

#[derive(Schema)]
struct ObjectCall<A: Schema> {
    reference: ObjectLease,
    args: A,
}
const MEMBER: &str = "Next(i64):Probe.Row?";
const READY: &str = "Ready():bool";

fn member(address: &str, reference: &ObjectLease, args: i64) -> (YogStatus, Vec<u8>) {
    request(
        address,
        &ObjectCall {
            reference: reference.clone(),
            args,
        },
    )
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
        "api/YogObjectInstance.java",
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
    let view_route = yog_ids::join("test", yog_ids::object_lease::VIEW);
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
        let cast_request = |reference: &ObjectLease, contract: &str| ObjectCall {
            reference: reference.clone(),
            args: contract.to_owned(),
        };
        assert_eq!(
            ROUTER
                .call_vec(ROUTER.resolve(&view_route), &[], java::run)
                .0,
            status::BAD_PAYLOAD
        );
        let (st, frame) = request(&view_route, &cast_request(&original, &view.contract));
        assert_eq!(st, status::OK);
        let cast = Option::<ObjectLease>::from_bytes(&frame).unwrap().unwrap();
        assert_eq!(
            (cast.space, cast.object, &cast.contract),
            (original.space, original.object, &view.contract)
        );
        assert_ne!(cast.lease, original.lease);
        for (reference, contract) in [
            (&original, "Probe.Other"),
            (&view, original.contract.as_str()),
        ] {
            let (st, frame) = request(&view_route, &cast_request(reference, contract));
            assert_eq!(
                (st, Option::<ObjectLease>::from_bytes(&frame)),
                (status::OK, Some(None))
            );
        }
        // The native caller serializes the shared ObjectArgument shape.
        // A separate JVM consumer generation retains the actual provider's
        // live object without adopting the caller's lease.
        env.call_static_method(
            jni_str!("dev/yog/ObjectProbe"),
            jni_str!("registerArgumentConsumer"),
            jni_sig!("()V"),
            &[],
        )
        .unwrap();
        let (_, frame) = request("test:object/open", &());
        let sender = ObjectLease::from_bytes(&frame).unwrap();
        let argument = ObjectArgument {
            provider: "test".into(),
            reference: sender.clone(),
        };
        let (st, frame) = request("test:object/accept-argument", &argument);
        assert_eq!(st, status::OK);
        let recipient = Option::<ObjectLease>::from_bytes(&frame).unwrap().unwrap();
        assert_eq!(
            (recipient.space, recipient.object, &recipient.contract),
            (sender.space, sender.object, &sender.contract)
        );
        assert_ne!(recipient.lease, sender.lease);
        let (_, frame) = request(&release, &sender);
        assert_eq!(bool::from_bytes(&frame), Some(true));
        let (st, frame) = request("test:object/accept-argument", &argument);
        assert_eq!(
            (st, Option::<ObjectLease>::from_bytes(&frame)),
            (status::OK, Some(None))
        );
        env.call_static_method(
            jni_str!("dev/yog/ObjectProbe"),
            jni_str!("checkArgument"),
            jni_sig!("()V"),
            &[],
        )
        .unwrap();
        let (_, frame) = request(&release, &recipient);
        assert_eq!(bool::from_bytes(&frame), Some(false));

        let next = yog_ids::object_method_address("test", &original.contract, MEMBER).unwrap();
        let next_view = yog_ids::object_method_address("test", &view.contract, MEMBER).unwrap();
        let ready = yog_ids::object_method_address("test", &original.contract, READY).unwrap();
        assert_ne!(next, next_view);
        assert!(yog_ids::valid_id(&next));
        assert_eq!(
            ROUTER.call_vec(ROUTER.resolve(&next), &[], java::run).0,
            status::BAD_PAYLOAD
        );
        let (st, frame) = request(
            &ready,
            &ObjectCall {
                reference: original.clone(),
                args: (),
            },
        );
        assert_eq!((st, bool::from_bytes(&frame)), (status::OK, Some(true)));
        assert_eq!(member(&next, &original, -1).0, status::FAILED);
        let forged_view = ObjectLease {
            contract: view.contract.clone(),
            ..alias.clone()
        };
        assert_eq!(member(&next_view, &forged_view, 0).0, status::NO_HANDLER);
        assert_eq!(member(&next, &view, 0).0, status::NO_HANDLER);
        let (st, frame) = member(&next_view, &cast, 0);
        assert_eq!(st, status::OK);
        assert_eq!(
            Option::<Row>::from_bytes(&frame),
            Some(Some(Row {
                name: "first".into(),
                value: i64::MIN
            }))
        );
        let (_, frame) = request(&release, &alias);
        assert_eq!(bool::from_bytes(&frame), Some(true));
        let (_, frame) = request(&release, &alias);
        assert_eq!(bool::from_bytes(&frame), Some(false));
        assert_eq!(member(&next, &alias, 0).0, status::NO_HANDLER);
        for lease in [&reopened, &view, &cast] {
            let (_, frame) = request(&release, lease);
            assert_eq!(bool::from_bytes(&frame), Some(true));
        }
        let (st, frame) = member(&next, &original, 0);
        assert_eq!(st, status::OK);
        assert_eq!(
            Option::<Row>::from_bytes(&frame),
            Some(Some(Row {
                name: "second".into(),
                value: i64::MAX
            }))
        );
        let (st, frame) = member(&next, &original, 0);
        assert_eq!(st, status::OK);
        assert_eq!(Option::<Row>::from_bytes(&frame), Some(None));
        let forged = ObjectLease {
            contract: "Probe.Other".into(),
            ..original.clone()
        };
        let (st, frame) = request(&retain, &forged);
        assert_eq!(st, status::OK);
        assert_eq!(Option::<ObjectLease>::from_bytes(&frame), Some(None));
        retire(env);
        assert_eq!(request(&retain, &original).0, status::NO_HANDLER);
        assert_eq!(
            request(&view_route, &cast_request(&original, &view.contract)).0,
            status::NO_HANDLER
        );
        register(env);
        let (st, frame) = request("test:object/open", &());
        assert_eq!(st, status::OK);
        let new = ObjectLease::from_bytes(&frame).unwrap();
        assert_ne!(new.space, original.space);
        assert_eq!((new.object, new.lease), (original.object, original.lease));
        let (st, frame) = request(&retain, &original);
        assert_eq!(st, status::OK);
        assert_eq!(Option::<ObjectLease>::from_bytes(&frame), Some(None));
        assert_eq!(member(&next, &original, 0).0, status::NO_HANDLER);
        let (st, frame) = member(&next, &new, 1);
        assert_eq!(st, status::OK);
        assert_eq!(
            Option::<Row>::from_bytes(&frame),
            Some(Some(Row {
                name: "first".into(),
                value: i64::MIN + 1
            }))
        );
        env.call_static_method(
            jni_str!("dev/yog/ObjectProbe"),
            jni_str!("consumerLifetime"),
            jni_sig!("()V"),
            &[],
        )
        .unwrap();
        env.call_static_method(
            jni_str!("dev/yog/ObjectProbe"),
            jni_str!("instanceOwnership"),
            jni_sig!("()V"),
            &[],
        )
        .unwrap();
        retire(env);
        Ok(())
    })
    .unwrap();
}
