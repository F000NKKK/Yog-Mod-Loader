//! Shared live-object argument carrier. Its wire value borrows authority;
//! only the sender's guard owns the original lease. A receiver must acquire
//! independent authority before retaining the object beyond the call.
use super::{__object_store, ObjectInstance, ObjectStore};
use crate::{RemoteObject, RemoteObjectLease};
use yog_event::bus::ObjectLease;

/// Wire data only: never implicitly adopt or release this reference.
/// The contract is selected by the checked method parameter.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq, yog_data::Schema)]
pub struct ObjectArgument {
    pub provider: String,
    pub reference: ObjectLease,
}

enum Pin {
    Local,
    Remote(RemoteObjectLease),
}

/// Keeps the sender's argument authority live until the call returns,
/// including error paths. A remote argument reuses the owner's exact view.
#[doc(hidden)]
pub struct ObjectArgumentGuard {
    value: ObjectArgument,
    pin: Pin,
}

impl ObjectArgumentGuard {
    pub fn wire(&self) -> Option<&ObjectArgument> {
        match &self.pin {
            Pin::Local => Some(&self.value),
            Pin::Remote(lease) => lease.reference().map(|_| &self.value),
        }
    }
}

impl Drop for ObjectArgumentGuard {
    fn drop(&mut self) {
        if matches!(self.pin, Pin::Local) {
            __object_store().release(&self.value.reference);
        }
    }
}

impl ObjectInstance {
    /// Prepare a borrowed argument, not an ownership transfer. The guard
    /// must live across serialization and dispatch.
    pub fn argument(&self, contract: &str) -> Option<ObjectArgumentGuard> {
        if let Some(owner) = self.remote_owner() {
            let (provider, lease) = owner.argument_view(contract)?;
            let value = ObjectArgument {
                provider: provider.to_owned(),
                reference: lease.reference()?.clone(),
            };
            Some(ObjectArgumentGuard {
                value,
                pin: Pin::Remote(lease),
            })
        } else {
            let provider = crate::mod_id();
            if !yog_ids::valid_namespace(provider) {
                return None;
            }
            let value = ObjectArgument {
                provider: provider.to_owned(),
                reference: self.publish(contract)?,
            };
            Some(ObjectArgumentGuard {
                value,
                pin: Pin::Local,
            })
        }
    }

    /// Recover an independent instance owner. A loopback resolves the
    /// admitted allocation without serialization or host reentry; a remote
    /// argument retains a new lease on its actual provider.
    pub fn receive_argument(value: &ObjectArgument, contract: &str) -> Option<Self> {
        if !yog_ids::valid_namespace(&value.provider)
            || contract.is_empty()
            || value.reference.contract != contract
        {
            return None;
        }
        if value.provider == crate::mod_id() {
            return __object_store().receive_argument(&value.reference);
        }
        Some(Self::remote(RemoteObject::retain_argument(
            &value.provider,
            &value.reference,
            contract,
        )?))
    }
}

impl ObjectStore {
    fn receive_argument(&self, reference: &ObjectLease) -> Option<ObjectInstance> {
        let state = self.0.lock();
        let super::State::Live(live) = &*state else {
            return None;
        };
        ObjectInstance::from_entry(live.entry(reference)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ObjectBindings, ObjectCell};
    use std::sync::Arc;

    #[test]
    fn loopback_argument_keeps_instance_and_exact_authority() {
        let store = ObjectStore::new();
        let mut table = ObjectBindings::<ObjectCell<i32>>::default();
        assert!(table.view("Read"));
        assert!(table.view("Write"));
        assert!(table.bind_mut("Read", "Read::Get():i32", |v, ()| *v));
        assert!(table.bind_mut("Write", "Write::Add(i32):i32", |v, n: i32| {
            *v += n;
            *v
        }));
        let owner = ObjectInstance::local(ObjectCell::new(1), &table);
        let full = owner.publish_with(&store, "Read", || Some(9)).unwrap();
        let admitted = store.receive_argument(&full).unwrap();
        assert!(owner.same_instance(&admitted));
        assert_eq!(
            admitted.call_method::<_, i32>("Write", "Write::Add(i32):i32", 2i32),
            Some(3)
        );

        // Build a restricted transfer of the same instance and check that
        // recovering a local owner cannot acquire a broader authority.
        let entry = {
            let state = store.0.lock();
            let super::super::State::Live(live) = &*state else {
                panic!("closed")
            };
            live.entry(&full).unwrap().clone()
        };
        let narrow = store
            .publish_erased_with(
                "Read",
                Arc::clone(&entry.value),
                &["Read"],
                entry.bindings.clone(),
                || panic!("already open"),
            )
            .unwrap();
        let received = store.receive_argument(&narrow).unwrap();
        assert!(received.same_instance(&owner));
        assert!(!received.supports_view("Write"));
        assert_eq!(
            received.call_method::<_, i32>("Write", "Write::Add(i32):i32", 99i32),
            None
        );
        assert!(
            received
                .publish_with(&store, "Write", || panic!("unauthorized view"))
                .is_none()
        );
        let again = received
            .publish_with(&store, "Read", || panic!("already open"))
            .unwrap();
        assert!(store.retain_view(&again, "Write").is_none());
        let forged = ObjectLease {
            contract: "Write".into(),
            ..narrow.clone()
        };
        assert!(store.receive_argument(&forged).is_none());
        assert!(store.release(&full));
        assert!(store.release(&narrow));
        assert!(store.receive_argument(&narrow).is_none());
        assert!(store.release(&again));
        assert_eq!(
            received.call_method::<_, i32>("Read", "Read::Get():i32", ()),
            Some(3)
        );
    }
}
