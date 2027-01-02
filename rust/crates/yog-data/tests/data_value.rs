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

#[test]
fn values_round_trip_as_named_schema_fields() {
    use yog_data::{DataLimits, Schema, frame, nbt, ydata};
    for line in include_str!("fixtures/nbt_ydata.tsv").lines() {
        let (raw, _) = line.split_once('\t').unwrap();
        let bytes: Vec<u8> = raw
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let value = DataValue::Compound(nbt::read_network(&bytes, DataLimits::default()).unwrap());
        let wire = frame::to_frame(&value);
        assert_eq!(frame::read_frame::<DataValue>(&wire), Some(value.clone()));
        assert_eq!(
            yog_data::binary::encode(&value.write()),
            ydata::encode(&value, DataLimits::default()).unwrap()
        );
    }
    let invalid = frame::to_frame(&yog_data::Value::List(vec![]));
    assert!(frame::read_frame::<DataValue>(&invalid).is_none());
}

#[test]
fn frame_bounds_are_checked_before_decoding() {
    use yog_data::{DataLimits, frame};
    let mut deep = DataValue::Int(7);
    for _ in 0..513 {
        deep = DataValue::Compound([("x".into(), deep)].into());
    }
    assert!(frame::read_frame::<DataValue>(&frame::to_frame(&deep)).is_none());
    let oversized = DataValue::ByteArray(vec![1; DataLimits::default().max_bytes]);
    assert!(frame::read_frame::<DataValue>(&frame::to_frame(&oversized)).is_none());
}
