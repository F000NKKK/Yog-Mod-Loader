use yog_data::{
    Value, binary,
    nbt::{
        NbtCompound, NbtList, NbtReadLimits, NbtTag, NbtValue, read_network, write_network, ydata,
    },
};

fn hex(source: &str) -> Vec<u8> {
    source
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn actual_minecraft_corpus_converts_exactly() {
    let limits = NbtReadLimits::default();
    let mut checked = 0;
    for line in include_str!("fixtures/snbt_1_21_5.tsv").lines() {
        let (_, encoded) = line.split_once('\t').unwrap();
        if encoded == "ERROR" {
            continue;
        }
        let expected = hex(encoded);
        let source = NbtValue::Compound(read_network(&expected, limits).unwrap());
        let stored = ydata::encode(&source, limits).unwrap();
        assert!(matches!(binary::decode(&stored).unwrap(), Value::List(_)));
        assert_eq!(
            ydata::encode(&ydata::decode(&stored, limits).unwrap(), limits).unwrap(),
            stored
        );
        let decoded = ydata::decode(&stored, limits).unwrap();
        assert_eq!(source, decoded);
        let NbtValue::Compound(decoded) = decoded else {
            panic!("compound")
        };
        assert_eq!(write_network(&decoded).unwrap(), expected);
        checked += 1;
    }
    assert_eq!(checked, 96);
}

#[test]
fn preserves_raw_float_bits_empty_list_type_and_literal_refs() {
    let value = NbtValue::Compound(NbtCompound::from([
        (
            "@keys".into(),
            NbtValue::String("@item:not_a_reference".into()),
        ),
        ("@@".into(), NbtValue::String("@@".into())),
        ("f32".into(), NbtValue::Float(f32::from_bits(0xffc0_1234))),
        (
            "f64".into(),
            NbtValue::Double(f64::from_bits(0xfff8_0000_0000_1234)),
        ),
        (
            "empty".into(),
            NbtValue::List(NbtList::new(NbtTag::Short, vec![]).unwrap()),
        ),
    ]));
    let limits = NbtReadLimits::default();
    let bytes = ydata::encode(&value, limits).unwrap();
    let decoded = ydata::decode(&bytes, limits).unwrap();
    assert_eq!(ydata::encode(&decoded, limits).unwrap(), bytes);
    let NbtValue::Compound(fields) = decoded else {
        panic!("compound")
    };
    assert_eq!(
        fields["@keys"],
        NbtValue::String("@item:not_a_reference".into())
    );
    assert_eq!(fields["@@"], NbtValue::String("@@".into()));
    assert!(matches!(fields["f32"], NbtValue::Float(value) if value.to_bits() == 0xffc0_1234));
    assert!(
        matches!(fields["f64"], NbtValue::Double(value) if value.to_bits() == 0xfff8_0000_0000_1234)
    );
    assert!(
        matches!(&fields["empty"], NbtValue::List(value) if value.element_tag() == NbtTag::Short && value.values().is_empty())
    );
}

#[test]
fn vanilla_depth_does_not_consume_ydata_depth_budget() {
    let limits = NbtReadLimits::default();
    let mut value = NbtValue::Int(7);
    for _ in 0..512 {
        value = NbtValue::Compound([("x".into(), value)].into());
    }
    let bytes = ydata::encode(&value, limits).unwrap();
    let mut decoded = ydata::decode(&bytes, limits).unwrap();
    for _ in 0..512 {
        let NbtValue::Compound(mut map) = decoded else {
            panic!("compound")
        };
        decoded = map.remove("x").unwrap();
    }
    assert_eq!(decoded, NbtValue::Int(7));
    let Value::List(mut nodes) = binary::decode(&bytes).unwrap() else {
        panic!("nodes")
    };
    nodes.insert(0, row(10, Value::List(vec![Value::Str("x".into())])));
    assert!(matches!(
        ydata::decode(&binary::encode(&Value::List(nodes)), limits),
        Err(ydata::YDataError::DepthLimit)
    ));
    let too_deep = NbtValue::Compound([("x".into(), value)].into());
    assert!(matches!(
        ydata::encode(&too_deep, limits),
        Err(ydata::YDataError::DepthLimit)
    ));
}

fn row(tag: i64, data: Value) -> Value {
    Value::List(vec![Value::Int(tag), data])
}

#[test]
fn refuses_invalid_nodes_and_limits() {
    let limits = NbtReadLimits::default();
    for nodes in [
        vec![],
        vec![row(0, Value::Null)],
        vec![row(1, Value::Int(128))],
        vec![row(5, Value::Float(1.0))],
        vec![row(8, Value::Str("@item:x".into()))],
        vec![row(10, Value::List(vec![Value::Str("x".into())]))],
        vec![
            row(
                10,
                Value::List(vec![Value::Str("x".into()), Value::Str("x".into())]),
            ),
            row(3, Value::Int(1)),
            row(3, Value::Int(2)),
        ],
        vec![
            row(9, Value::List(vec![Value::Int(1), Value::Int(1)])),
            row(3, Value::Int(1)),
        ],
        vec![row(
            9,
            Value::List(vec![Value::Int(1), Value::Int(i64::MAX)]),
        )],
        vec![row(3, Value::Int(1)), row(3, Value::Int(2))],
    ] {
        assert!(ydata::decode(&binary::encode(&Value::List(nodes)), limits).is_err());
    }
    let value = NbtValue::Int(1);
    let bytes = ydata::encode(&value, limits).unwrap();
    for restricted in [
        NbtReadLimits {
            max_bytes: 0,
            ..limits
        },
        NbtReadLimits {
            max_values: 0,
            ..limits
        },
    ] {
        assert!(ydata::encode(&value, restricted).is_err());
        assert!(ydata::decode(&bytes, restricted).is_err());
    }
}

/// The JVM probe consumes the identical version-controlled vectors.
#[test]
fn exact_java_vectors() {
    use std::fmt::Write;
    let limits = NbtReadLimits::default();
    let mut output = String::new();
    let mut cases = Vec::new();
    for line in include_str!("fixtures/snbt_1_21_5.tsv").lines() {
        let (_, encoded) = line.split_once('\t').unwrap();
        if encoded != "ERROR" {
            cases.push(read_network(&hex(encoded), limits).unwrap());
        }
    }
    cases.push(NbtCompound::from([
        ("@a".into(), NbtValue::String("@@literal".into())),
        (
            "\u{e000}".into(),
            NbtValue::Float(f32::from_bits(0xffc0_1234)),
        ),
        (
            "🌍".into(),
            NbtValue::Double(f64::from_bits(0xfff8_0000_0000_1234)),
        ),
        (
            "empty".into(),
            NbtValue::List(NbtList::new(NbtTag::Short, vec![]).unwrap()),
        ),
    ]));
    for case in cases {
        for byte in write_network(&case).unwrap() {
            write!(output, "{byte:02x}").unwrap();
        }
        output.push('\t');
        for byte in ydata::encode(&NbtValue::Compound(case), limits).unwrap() {
            write!(output, "{byte:02x}").unwrap();
        }
        output.push('\n');
    }
    assert_eq!(output, include_str!("fixtures/nbt_ydata.tsv"));
}

#[test]
fn public_data_model_is_the_same_value_in_every_adapter() {
    use yog_data::{DataCompound, DataKind, DataLimits, DataList, DataValue, ydata};
    let fields = DataCompound::from([
        ("name".into(), DataValue::String("block".into())),
        ("count".into(), DataValue::Int(7)),
        (
            "empty".into(),
            DataValue::List(DataList::new(DataKind::Long, vec![]).unwrap()),
        ),
    ]);
    let value = DataValue::Compound(fields);
    assert_eq!(value.kind(), DataKind::Compound);
    assert_eq!(
        value.field("name").and_then(DataValue::as_str),
        Some("block")
    );
    assert_eq!(value.field("missing"), None);
    assert_eq!(value.field("count").and_then(DataValue::as_str), None);
    assert_eq!(DataValue::Int(1).into_compound(), Err(DataValue::Int(1)));
    let encoded = ydata::encode(&value, DataLimits::default()).unwrap();
    let decoded = ydata::decode(&encoded, DataLimits::default()).unwrap();
    let fields = decoded.into_compound().unwrap();
    // NBT is an adapter only. No conversion to a second value tree.
    let bytes = write_network(&fields).unwrap();
    assert_eq!(read_network(&bytes, DataLimits::default()).unwrap(), fields);
}
