use yog_data::{DataKind, DataList, DataValue};

#[test]
fn exact_value_equality_preserves_float_payloads() {
    for (a, b) in [
        (DataValue::Float(0.0), DataValue::Float(-0.0)),
        (
            DataValue::Float(f32::from_bits(0x7fc0_0001)),
            DataValue::Float(f32::from_bits(0x7fc0_0002)),
        ),
        (DataValue::Double(0.0), DataValue::Double(-0.0)),
        (
            DataValue::Double(f64::from_bits(0x7ff8_0000_0000_0001)),
            DataValue::Double(f64::from_bits(0x7ff8_0000_0000_0002)),
        ),
    ] {
        assert_eq!(a, a.clone());
        assert_eq!(b, b.clone());
        assert_ne!(a, b);
        let wrap = |value| DataValue::Compound([("x".into(), value)].into());
        assert_eq!(wrap(a.clone()), wrap(a.clone()));
        assert_ne!(wrap(a), wrap(b));
    }
}

#[test]
fn exact_kinds_and_list_types_distinguish_values() {
    assert_ne!(DataValue::Byte(1), DataValue::Short(1));
    assert_ne!(DataValue::IntArray(vec![1]), DataValue::LongArray(vec![1]));
    assert_ne!(
        DataValue::List(DataList::new(DataKind::End, vec![]).unwrap()),
        DataValue::List(DataList::new(DataKind::Int, vec![]).unwrap()),
    );
    assert_ne!(
        DataValue::List(DataList::new(DataKind::Float, vec![DataValue::Float(0.0)]).unwrap()),
        DataValue::List(DataList::new(DataKind::Float, vec![DataValue::Float(-0.0)]).unwrap()),
    );
}

#[test]
fn exact_values_can_be_used_as_collection_keys() {
    use std::collections::HashSet;
    let nested =
        |bits| DataValue::Compound([("x".into(), DataValue::Float(f32::from_bits(bits)))].into());
    let mut keys = HashSet::new();
    assert!(keys.insert(nested(0x7fc0_0001)));
    assert!(!keys.insert(nested(0x7fc0_0001)));
    assert!(keys.insert(nested(0x7fc0_0002)));
    assert!(keys.insert(DataValue::Float(0.0)));
    assert!(keys.insert(DataValue::Float(-0.0)));
    assert_eq!(keys.len(), 4);
    assert!(keys.contains(&nested(0x7fc0_0001)));
}
