//! Shared generated argument codecs: the local value and the wire shape
//! are deliberately independent. Pins live until the remote call returns.
use super::{ObjectArgumentGuard, ObjectInstance};
use std::{collections::BTreeMap, marker::PhantomData};
use yog_data::Schema;
use yog_event::bus::ObjectArgument;

/// A checked closed interface identity supplied by the generator.
#[doc(hidden)]
pub trait ObjectContract {
    const ID: &'static str;
}

/// A composable argument transfer, independent of concrete user classes.
/// Only the wire representation implements Schema.
#[doc(hidden)]
pub trait ObjectArguments {
    type Local: 'static;
    type Wire: Schema;
    type Pin;

    fn valid(_value: &Self::Local) -> bool {
        true
    }

    fn encode(value: Self::Local) -> Option<(Self::Wire, Self::Pin)>;
    fn decode(value: Self::Wire) -> Option<Self::Local>;
}

/// Ordinary value arguments retain their existing wire ABI.
#[doc(hidden)]
pub struct ValueArguments<T>(PhantomData<T>);

impl<T: Schema + 'static> ObjectArguments for ValueArguments<T> {
    type Local = T;
    type Wire = T;
    type Pin = ();

    fn encode(value: T) -> Option<(T, ())> {
        Some((value, ()))
    }

    fn decode(value: T) -> Option<T> {
        Some(value)
    }
}

/// Any implementation of an exact interface is a live object argument.
/// The same pin and carrier apply to every generated nominal class.
#[doc(hidden)]
pub struct LiveArgument<C>(PhantomData<C>);

impl<C: ObjectContract> ObjectArguments for LiveArgument<C> {
    type Local = ObjectInstance;
    type Wire = ObjectArgument;
    type Pin = ObjectArgumentGuard;

    fn valid(value: &ObjectInstance) -> bool {
        value.supports_view(C::ID)
    }

    fn encode(value: ObjectInstance) -> Option<(ObjectArgument, ObjectArgumentGuard)> {
        let pin = value.argument(C::ID)?;
        Some((pin.wire()?.clone(), pin))
    }

    fn decode(value: ObjectArgument) -> Option<ObjectInstance> {
        ObjectInstance::receive_argument(&value, C::ID)
    }
}

/// Composable nullable arguments; absence is a real value, not failure.
#[doc(hidden)]
pub struct OptionalArgument<A>(PhantomData<A>);

impl<A: ObjectArguments> ObjectArguments for OptionalArgument<A> {
    type Local = Option<A::Local>;
    type Wire = Option<A::Wire>;
    type Pin = Option<A::Pin>;

    fn valid(value: &Self::Local) -> bool {
        value.as_ref().is_none_or(A::valid)
    }

    fn encode(value: Self::Local) -> Option<(Self::Wire, Self::Pin)> {
        match value {
            None => Some((None, None)),
            Some(value) => {
                let (wire, pin) = A::encode(value)?;
                Some((Some(wire), Some(pin)))
            }
        }
    }

    fn decode(value: Self::Wire) -> Option<Self::Local> {
        match value {
            None => Some(None),
            Some(value) => Some(Some(A::decode(value)?)),
        }
    }
}

/// Ordered composition is useful both for arguments and nested tuples.
#[doc(hidden)]
pub struct PairArguments<A, B>(PhantomData<(A, B)>);

impl<A: ObjectArguments, B: ObjectArguments> ObjectArguments for PairArguments<A, B> {
    type Local = (A::Local, B::Local);
    type Wire = (A::Wire, B::Wire);
    type Pin = (A::Pin, B::Pin);

    fn valid((a, b): &Self::Local) -> bool {
        A::valid(a) && B::valid(b)
    }

    fn encode((a, b): Self::Local) -> Option<(Self::Wire, Self::Pin)> {
        let (a, a_pin) = A::encode(a)?;
        let (b, b_pin) = B::encode(b)?;
        Some(((a, b), (a_pin, b_pin)))
    }

    fn decode((a, b): Self::Wire) -> Option<Self::Local> {
        Some((A::decode(a)?, B::decode(b)?))
    }
}

/// One recursive sequence codec supports all element transfers.
#[doc(hidden)]
pub struct ListArguments<A>(PhantomData<A>);

impl<A: ObjectArguments> ObjectArguments for ListArguments<A> {
    type Local = Vec<A::Local>;
    type Wire = Vec<A::Wire>;
    type Pin = Vec<A::Pin>;

    fn valid(value: &Self::Local) -> bool {
        value.iter().all(A::valid)
    }

    fn encode(value: Self::Local) -> Option<(Self::Wire, Self::Pin)> {
        let mut wire = Vec::with_capacity(value.len());
        let mut pins = Vec::with_capacity(value.len());
        for item in value {
            let (item, pin) = A::encode(item)?;
            wire.push(item);
            pins.push(pin);
        }
        Some((wire, pins))
    }

    fn decode(value: Self::Wire) -> Option<Self::Local> {
        value.into_iter().map(A::decode).collect()
    }
}

/// A string-key dictionary composes the same recursive value/lease codec.
/// The wire shape is the ordinary named Schema map, not an object protocol.
#[doc(hidden)]
pub struct MapArguments<A>(PhantomData<A>);

impl<A: ObjectArguments> ObjectArguments for MapArguments<A> {
    type Local = BTreeMap<String, A::Local>;
    type Wire = BTreeMap<String, A::Wire>;
    type Pin = Vec<A::Pin>;

    fn valid(value: &Self::Local) -> bool {
        value.values().all(A::valid)
    }

    fn encode(value: Self::Local) -> Option<(Self::Wire, Self::Pin)> {
        let mut wire = BTreeMap::new();
        let mut pins = Vec::with_capacity(value.len());
        for (key, item) in value {
            let (item, pin) = A::encode(item)?;
            wire.insert(key, item);
            pins.push(pin);
        }
        Some((wire, pins))
    }

    fn decode(value: Self::Wire) -> Option<Self::Local> {
        value
            .into_iter()
            .map(|(key, item)| Some((key, A::decode(item)?)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::objects::ObjectStore;
    use crate::{ObjectBindings, ObjectCell};

    struct Count;
    impl ObjectContract for Count {
        const ID: &'static str = "Count";
    }

    #[test]
    fn local_nested_arguments_use_identity_without_host_or_encoding() {
        type Args = ListArguments<
            OptionalArgument<PairArguments<LiveArgument<Count>, ValueArguments<i32>>>,
        >;
        let mut table = ObjectBindings::<ObjectCell<i32>>::default();
        assert!(table.view("Count"));
        assert!(table.bind_mut("Count", "Add", |state, n: i32| {
            *state += n;
            *state
        }));
        let value = ObjectInstance::local(ObjectCell::new(0), &table);
        let mut use_table = ObjectBindings::<()>::default();
        assert!(use_table.view("Consumer"));
        assert!(use_table.bind(
            "Consumer",
            "Use",
            |_, args: <Args as ObjectArguments>::Local| {
                let (a, n) = args[0].as_ref().unwrap();
                let (b, m) = args[2].as_ref().unwrap();
                assert!(args[1].is_none());
                assert!(a.same_instance(b));
                a.call_method::<_, i32>("Count", "Add", *n).unwrap();
                b.call_method::<_, i32>("Count", "Add", *m).unwrap()
            }
        ));
        let consumer = ObjectInstance::local((), &use_table);
        let args = || vec![Some((value.clone(), 1)), None, Some((value.clone(), 2))];
        assert_eq!(
            consumer.call_method_with::<Args, i32>("Consumer", "Use", args()),
            Some(3)
        );
        assert_eq!(
            consumer.call_method_with::<Args, i32>("Consumer", "Use", args()),
            Some(6)
        );
        let other = ObjectInstance::local((), &use_table);
        assert!(
            consumer
                .call_method_with::<Args, i32>(
                    "Consumer",
                    "Use",
                    vec![Some((other, 8)), None, Some((value.clone(), 2))]
                )
                .is_none()
        );
        assert_eq!(value.call_method::<_, i32>("Count", "Add", 0), Some(6));
    }

    #[test]
    fn receiver_and_slot_are_admitted_before_argument_transfer() {
        let mut table = ObjectBindings::<()>::default();
        assert!(table.view("Count"));
        assert!(table.bind("Count", "Get", |_, n: i32| n));
        let value = ObjectInstance::local((), &table);
        struct NoValidation;
        impl ObjectArguments for NoValidation {
            type Local = i32;
            type Wire = i32;
            type Pin = ();
            fn valid(_: &i32) -> bool {
                panic!("wrong local slot validated")
            }
            fn encode(_: i32) -> Option<(i32, ())> {
                panic!("local slot encoded")
            }
            fn decode(_: i32) -> Option<i32> {
                panic!("local slot decoded")
            }
        }
        assert_eq!(
            value.call_method_with::<NoValidation, i32>("Count", "Wrong", 5),
            None
        );
        let store = ObjectStore::new();
        let lease = value.publish_with(&store, "Count", || Some(9)).unwrap();
        assert_eq!(
            store.call_bound_with::<i32, i32>(&lease, "Count", "Wrong", || panic!(
                "wrong slot decoded"
            )),
            None
        );
        assert_eq!(
            store.call_bound_with::<i64, i32>(&lease, "Count", "Get", || panic!(
                "wrong type decoded"
            )),
            None
        );
        assert_eq!(
            store.call_bound_with::<i32, i32>(&lease, "Count", "Get", || Some(7)),
            Some(7)
        );
        assert!(store.release(&lease));
        assert_eq!(
            store.call_bound_with::<i32, i32>(&lease, "Count", "Get", || panic!(
                "stale receiver decoded"
            )),
            None
        );
    }
}
