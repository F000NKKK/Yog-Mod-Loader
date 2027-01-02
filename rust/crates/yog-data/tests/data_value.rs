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

#[test]
fn compound_merge_preserves_unrelated_values_and_moves_buffers() {
    fn compound(entries: &[(&str, DataValue)]) -> DataValue {
        DataValue::Compound(
            entries
                .iter()
                .map(|(key, value)| ((*key).into(), value.clone()))
                .collect(),
        )
    }

    let original = compound(&[
        (
            "nested",
            compound(&[
                ("keep", DataValue::Short(1)),
                ("replace", DataValue::Int(3)),
            ]),
        ),
        ("array", DataValue::IntArray(vec![1, 2])),
        ("unchanged", DataValue::ByteArray(vec![4, 5, 6])),
        ("scalar", DataValue::Byte(9)),
        (
            "list",
            DataValue::List(DataList::new(DataKind::Int, vec![]).unwrap()),
        ),
    ]);
    let DataValue::ByteArray(untouched) = original.field("unchanged").unwrap() else {
        unreachable!()
    };
    let buffer = untouched.as_ptr();
    let patch = compound(&[
        (
            "nested",
            compound(&[
                ("replace", DataValue::Long(7)),
                ("added", DataValue::String("new".into())),
            ]),
        ),
        ("array", DataValue::LongArray(vec![8])),
        ("scalar", compound(&[])),
        (
            "list",
            DataValue::List(DataList::new(DataKind::End, vec![]).unwrap()),
        ),
    ]);
    let merged = original.merged(patch).unwrap();
    let nested = merged.field("nested").unwrap();
    assert_eq!(nested.field("keep"), Some(&DataValue::Short(1)));
    assert_eq!(nested.field("replace"), Some(&DataValue::Long(7)));
    assert_eq!(
        nested.field("added"),
        Some(&DataValue::String("new".into()))
    );
    assert_eq!(merged.field("array"), Some(&DataValue::LongArray(vec![8])));
    assert_eq!(merged.field("scalar"), Some(&compound(&[])));
    assert_eq!(
        merged.field("list"),
        Some(&DataValue::List(
            DataList::new(DataKind::End, vec![]).unwrap()
        ))
    );
    let DataValue::ByteArray(untouched) = merged.field("unchanged").unwrap() else {
        unreachable!()
    };
    assert_eq!(untouched.as_ptr(), buffer);
    assert_eq!(untouched, &[4, 5, 6]);
    let encoded = yog_data::ydata::encode(&merged, yog_data::DataLimits::default()).unwrap();
    assert_eq!(
        yog_data::ydata::decode(&encoded, yog_data::DataLimits::default()).unwrap(),
        merged
    );
    assert_eq!(merged.clone().merged(compound(&[])), Some(merged.clone()));
    assert_eq!(merged.clone().merged(DataValue::Int(0)), None);
    assert_eq!(DataValue::Int(0).merged(merged), None);
}

#[test]
fn compound_merge_replaces_every_noncompound_pair_without_coercion() {
    let values = [
        DataValue::Byte(-1),
        DataValue::Short(-2),
        DataValue::Int(-3),
        DataValue::Long(-4),
        DataValue::Float(f32::from_bits(0x7fc0_0001)),
        DataValue::Double(-0.0),
        DataValue::ByteArray(vec![-1]),
        DataValue::String("🧪".into()),
        DataValue::List(DataList::new(DataKind::Long, vec![]).unwrap()),
        DataValue::Compound([("old".into(), DataValue::Int(1))].into()),
        DataValue::IntArray(vec![-2]),
        DataValue::LongArray(vec![i64::MAX]),
    ];
    let wrap = |value: &DataValue| DataValue::Compound([("field".into(), value.clone())].into());
    for previous in &values {
        for next in &values {
            let actual = wrap(previous).merged(wrap(next)).unwrap();
            assert_eq!(actual.field("field"), Some(next));
        }
    }
}
