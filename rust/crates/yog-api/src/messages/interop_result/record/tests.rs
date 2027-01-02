use super::*;
use yog_data::{MapRef, schema::RESULT_OK};
use yog_event::Message;

#[derive(Debug, Clone, PartialEq, yog_data::Schema)]
#[data(crate = "yog_data")]
struct Item {
    id: String,
    data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, yog_data::Schema)]
#[data(crate = "yog_data")]
struct Stack {
    resource: Item,
    amount: u64,
}

#[derive(Debug, Clone, PartialEq, yog_data::Schema)]
#[data(crate = "yog_data")]
struct Network {
    #[data(rename = "network-id")]
    network: u64,
    size: u32,
    frozen: bool,
    contents: Vec<Stack>,
    label: Option<String>,
    #[data(default)]
    priority: i32,
}

fn sample() -> Network {
    Network {
        network: u64::MAX,
        size: u32::MAX,
        frozen: false,
        contents: vec![Stack {
            resource: Item {
                id: "@资源🌍".into(),
                data: vec![0, 128, 255],
            },
            amount: (1u64 << 63) + 1,
        }],
        label: Some(String::new()),
        priority: 0,
    }
}

fn decoded<T: Schema>(frame: &[u8]) -> Option<Result<T, String>> {
    WireResult::<RecordPayload<T>, String>::from_bytes(frame).map(|w| w.0.map(|v| v.0))
}

fn success(value: Value) -> Vec<u8> {
    Value::Map([(RESULT_OK.to_owned(), value)].into_iter().collect()).to_bytes()
}

#[test]
fn compound_success_preserves_provider_keys_and_unsigned_widths() {
    let network = sample();
    let value = network.write();
    let Value::Map(fields) = &value else {
        panic!("derived wire record");
    };
    assert!(fields.get("network-id").is_some());
    assert!(fields.get("network").is_none());
    assert_eq!(
        decoded::<Network>(&Ok::<_, String>(network.clone()).to_bytes()),
        Some(Ok(network.clone()))
    );
    assert_eq!(
        decoded::<Option<Network>>(&Ok::<_, String>(Some(network.clone())).to_bytes()),
        Some(Ok(Some(network)))
    );
    assert_eq!(
        decoded::<Option<Network>>(&Ok::<Option<Network>, String>(None).to_bytes()),
        Some(Ok(None))
    );
    assert_eq!(
        decoded::<Option<Network>>(
            &Err::<Option<Network>, _>("provider failed".to_owned()).to_bytes()
        ),
        Some(Err("provider failed".to_owned()))
    );
    assert_eq!(decoded::<Network>(&[255]), None);
}

#[test]
fn compound_success_rejects_unknown_missing_and_coercible_fields() {
    let network = sample();
    let Value::Map(fields) = network.write() else {
        panic!("derived wire record");
    };
    for (field, invalid) in [
        ("size", Value::Float(1.0)),
        ("size", Value::Int(-1)),
        ("size", Value::Int(i64::MAX)),
        ("frozen", Value::Int(0)),
        ("network-id", Value::Str("42".into())),
        ("contents", Value::Map(Default::default())),
        ("label", Value::Str("@unescaped".into())),
        ("unknown", Value::Null),
    ] {
        let mut broken = fields.clone();
        broken.insert(field, invalid);
        assert!(
            decoded::<Network>(&success(Value::Map(broken))).is_none(),
            "{field}"
        );
    }
    // The historical generic Schema accepts a whole floating-point value
    // as an integer. The checked export decoder must not.
    let mut coercible = fields.clone();
    coercible.insert("size", Value::Float(1.0));
    let frame = success(Value::Map(coercible));
    let legacy = Result::<Option<Network>, String>::from_bytes(&frame)
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(legacy.size, 1);
    assert!(decoded::<Option<Network>>(&frame).is_none());
    let mut broken = fields.clone();
    broken.remove("network-id");
    broken.insert("network", Value::Int(1));
    assert!(decoded::<Network>(&success(Value::Map(broken))).is_none());
    let mut broken = fields.clone();
    broken.remove("size");
    assert!(decoded::<Network>(&success(Value::Map(broken))).is_none());

    let mut omitted = fields;
    omitted.remove("priority");
    omitted.remove("label");
    let mut expected = network;
    expected.label = None;
    assert_eq!(
        decoded::<Network>(&success(Value::Map(omitted))),
        Some(Ok(expected))
    );
}

#[test]
fn nested_record_checks_list_elements_before_schema_coercion() {
    let original = sample();
    for invalid in [Value::Int(256), Value::Int(-1), Value::Float(1.0)] {
        let Value::Map(mut root) = original.write() else {
            panic!("root")
        };
        let Some(Value::List(stacks)) = root.get_mut("contents") else {
            panic!("contents")
        };
        let Value::Map(stack) = &mut stacks[0] else {
            panic!("stack")
        };
        let Some(Value::Map(resource)) = stack.get_mut("resource") else {
            panic!("resource")
        };
        resource.insert("data", Value::List(vec![invalid]));
        assert!(decoded::<Network>(&success(Value::Map(root))).is_none());
    }

    let Value::Map(mut root) = original.write() else {
        panic!("root")
    };
    let Some(Value::List(stacks)) = root.get_mut("contents") else {
        panic!("contents")
    };
    let Value::Map(stack) = &mut stacks[0] else {
        panic!("stack")
    };
    let Some(Value::Map(resource)) = stack.get_mut("resource") else {
        panic!("resource")
    };
    resource.insert("extra", Value::Bool(true));
    assert!(decoded::<Network>(&success(Value::Map(root))).is_none());
}

#[test]
fn duplicate_field_and_non_record_payload_are_not_canonical() {
    // Owned Value maps cannot express duplicate keys, but a borrowed tagged
    // map may. Validate the original borrowed shape before Schema::read.
    let fields = [
        ("id", ValueRef::Str("first")),
        ("id", ValueRef::Str("second")),
        ("data", ValueRef::List(&[])),
    ];
    assert!(!RecordPayload::<Item>::canonical(&ValueRef::Map(MapRef(
        &fields
    ))));

    #[derive(yog_data::Schema)]
    #[data(crate = "yog_data")]
    struct OptionalPair {
        id: String,
        note: Option<String>,
    }
    let duplicate = [
        ("id", ValueRef::Str("first")),
        ("id", ValueRef::Str("second")),
    ];
    // Same map length as the schema, all keys individually known, optional
    // missing field permitted: only uniqueness can reject this payload.
    assert!(!RecordPayload::<OptionalPair>::canonical(&ValueRef::Map(
        MapRef(&duplicate)
    )));
    assert!(decoded::<u32>(&Ok::<_, String>(1u32).to_bytes()).is_none());
    assert!(decoded::<Option<u32>>(&Ok::<_, String>(None::<u32>).to_bytes()).is_none());
    assert!(
        decoded::<Option<Option<Item>>>(&Ok::<_, String>(Some(None::<Item>)).to_bytes()).is_none()
    );
}

fn decoded_list<T: Schema>(frame: &[u8]) -> Option<Result<T, String>> {
    WireResult::<ListPayload<T>, String>::from_bytes(frame).map(|w| w.0.map(|v| v.0))
}

#[test]
fn root_lists_preserve_empty_null_unsigned_and_nested_records() {
    let sample = vec![vec![sample()], vec![]];
    assert_eq!(
        decoded_list::<Vec<Vec<Network>>>(&Ok::<_, String>(sample.clone()).to_bytes()),
        Some(Ok(sample))
    );
    assert_eq!(
        decoded_list::<Option<Vec<u64>>>(
            &Ok::<_, String>(Some(vec![0, 1 << 63, u64::MAX])).to_bytes()
        ),
        Some(Ok(Some(vec![0, 1 << 63, u64::MAX])))
    );
    assert_eq!(
        decoded_list::<Option<Vec<u64>>>(&Ok::<_, String>(Some(Vec::<u64>::new())).to_bytes()),
        Some(Ok(Some(vec![])))
    );
    assert_eq!(
        decoded_list::<Option<Vec<u64>>>(&Ok::<_, String>(None::<Vec<u64>>).to_bytes()),
        Some(Ok(None))
    );
    assert_eq!(
        decoded_list::<Vec<u16>>(&Err::<Vec<u16>, _>("missing".to_owned()).to_bytes()),
        Some(Err("missing".to_owned()))
    );
    assert_eq!(decoded_list::<Vec<u16>>(&[255]), None);
    assert_eq!(
        decoded_list::<Vec<String>>(
            &Ok::<_, String>(vec!["@资源🌍".to_owned(), String::new()]).to_bytes()
        ),
        Some(Ok(vec!["@资源🌍".to_owned(), String::new()]))
    );
}

#[test]
fn root_lists_reject_coercion_wrong_width_wrong_shape_and_root_type() {
    for value in [
        Value::Int(-1),
        Value::Int(65536),
        Value::Float(1.0),
        Value::Bool(true),
        Value::Str("1".into()),
        Value::Null,
    ] {
        assert_eq!(
            decoded_list::<Vec<u16>>(&success(Value::List(vec![value]))),
            None
        );
    }
    for value in [
        Value::Bytes(vec![1]),
        Value::Map(Default::default()),
        Value::Null,
    ] {
        assert_eq!(decoded_list::<Vec<u8>>(&success(value)), None);
    }
    assert_eq!(decoded_list::<u16>(&Ok::<_, String>(1u16).to_bytes()), None);
    assert_eq!(
        decoded_list::<Option<Option<Vec<u16>>>>(
            &Ok::<_, String>(Some(None::<Vec<u16>>)).to_bytes()
        ),
        None
    );
    assert_eq!(
        decoded::<Vec<u16>>(&Ok::<_, String>(vec![1u16]).to_bytes()),
        None
    );
    assert_eq!(
        decoded_list::<Network>(&Ok::<_, String>(sample()).to_bytes()),
        None
    );
    assert_eq!(
        decoded_list::<Vec<Network>>(&success(Value::List(vec![Value::Map(Default::default())]))),
        None
    );
}

#[test]
fn root_lists_preserve_each_primitive_width() {
    macro_rules! exact {
        ($($ty:ty => $values:expr),+ $(,)?) => {$(
            let values: Vec<$ty> = $values;
            assert_eq!(decoded_list::<Vec<$ty>>(&Ok::<_, String>(values.clone()).to_bytes()),Some(Ok(values)));
        )+};
    }
    exact!(
        bool => vec![true,false,true],
        i8 => vec![i8::MIN,0,i8::MAX],
        i16 => vec![i16::MIN,0,i16::MAX],
        i32 => vec![i32::MIN,0,i32::MAX],
        i64 => vec![i64::MIN,0,i64::MAX],
        u8 => vec![0,128,u8::MAX],
        u16 => vec![0,256,u16::MAX],
        u32 => vec![0,1<<31,u32::MAX],
        u64 => vec![0,1<<63,u64::MAX],
        f32 => vec![f32::MIN,-0.0,0.5,f32::MAX],
        f64 => vec![f64::MIN,-0.0,0.5,f64::MAX],
    );
    let input = vec![-0.0f32, 0.0, f32::INFINITY, f32::NEG_INFINITY];
    let decoded = decoded_list::<Vec<f32>>(&Ok::<_, String>(input.clone()).to_bytes())
        .unwrap()
        .unwrap();
    assert_eq!(
        input.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        decoded.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
}

#[derive(Debug, Clone, PartialEq, yog_data::Schema)]
#[data(crate = "yog_data")]
struct Positional {
    #[data(rename = "wire-position")]
    position: (u8, u64),
    entries: Vec<(String, Option<i16>)>,
}
impl super::super::ExportResultValue for Positional {
    fn canonical(value: &ValueRef<'_>) -> bool {
        super::canonical_export_record::<Self>(
            value,
            &[
                <(u8, u64)>::canonical,
                <Vec<(String, Option<i16>)>>::canonical,
            ],
        )
    }
}

#[test]
fn typed_record_checks_tuple_fields_and_nested_lists() {
    let source = Positional {
        position: (255, u64::MAX),
        entries: vec![("@data".into(), Some(i16::MIN)), ("".into(), None)],
    };
    let reply = Ok::<_, String>((source.clone(), false)).to_bytes();
    assert_eq!(
        WireResult::<(Positional, bool), String>::from_bytes(&reply)
            .unwrap()
            .0,
        Ok((source.clone(), false))
    );
    let Value::Map(fields) = source.write() else {
        panic!("record")
    };
    for (name, value) in [
        (
            "wire-position",
            Value::List(vec![Value::Int(256), Value::Int(0)]),
        ),
        ("wire-position", Value::List(vec![Value::Int(1)])),
        (
            "entries",
            Value::List(vec![Value::List(vec![
                Value::Str("@unescaped".into()),
                Value::Null,
            ])]),
        ),
        (
            "entries",
            Value::List(vec![Value::List(vec![
                Value::Str("x".into()),
                Value::Float(1.0),
            ])]),
        ),
        ("unknown", Value::Null),
    ] {
        let mut malformed = fields.clone();
        malformed.insert(name, value);
        let reply = success(Value::List(vec![Value::Map(malformed), Value::Bool(false)]));
        assert!(WireResult::<(Positional, bool), String>::from_bytes(&reply).is_none());
    }
    let mut missing = fields;
    missing.remove("wire-position");
    assert!(WireResult::<Positional, String>::from_bytes(&success(Value::Map(missing))).is_none());
    let tuple = [ValueRef::Int(1), ValueRef::Int(2)];
    let duplicate = [
        ("wire-position", ValueRef::List(&tuple)),
        ("wire-position", ValueRef::List(&tuple)),
        ("entries", ValueRef::List(&[])),
    ];
    assert!(!Positional::canonical(&ValueRef::Map(MapRef(&duplicate))));
}

#[test]
fn compound_maps_use_the_same_nested_schema_validation() {
    use std::collections::BTreeMap;
    #[derive(Debug, Clone, PartialEq, yog_data::Schema)]
    #[data(crate = "yog_data")]
    struct MapRecord {
        entries: BTreeMap<String, Option<Vec<u64>>>,
    }
    let value = MapRecord {
        entries: BTreeMap::from([
            ("comment".to_owned(), Some(vec![u64::MAX])),
            ("_".to_owned(), None),
            ("$".to_owned(), Some(vec![])),
        ]),
    };
    assert_eq!(
        decoded::<MapRecord>(&Ok::<_, String>(value.clone()).to_bytes()),
        Some(Ok(value.clone()))
    );
    assert_eq!(
        decoded_list::<Vec<MapRecord>>(&Ok::<_, String>(vec![value.clone()]).to_bytes()),
        Some(Ok(vec![value.clone()]))
    );
    let Value::Map(mut root) = value.write() else {
        panic!("record")
    };
    let Some(Value::Map(entries)) = root.get_mut("entries") else {
        panic!("map")
    };
    entries.insert("comment", Value::List(vec![Value::Bool(true)]));
    assert!(decoded::<MapRecord>(&success(Value::Map(root))).is_none());
}

#[test]
fn tagged_payloads_are_canonical_without_erasing_tuple_types() {
    #[derive(Debug, Clone, PartialEq, yog_data::Schema)]
    #[data(crate = "yog_data", tag = "case")]
    enum Choice {
        Empty,
        #[data(rename = "pair-v2")]
        Pair {
            #[data(rename = "wire-data")]
            data: (u8, String),
        },
        Count(u16),
    }
    impl super::super::ExportResultValue for Choice {
        fn canonical(value: &ValueRef<'_>) -> bool {
            super::canonical_export_enum::<Self>(
                value,
                &[&[], &[<(u8, String)>::canonical], &[u16::canonical]],
            )
        }
    }
    let source = Choice::Pair {
        data: (255, "@name".into()),
    };
    for choice in [Choice::Empty, source.clone(), Choice::Count(u16::MAX)] {
        let reply = Ok::<_, String>(choice.clone()).to_bytes();
        assert_eq!(
            WireResult::<Choice, String>::from_bytes(&reply).unwrap().0,
            Ok(choice)
        );
    }
    let Value::Map(fields) = source.write() else {
        panic!("tagged map");
    };
    for (name, value) in [
        ("case", Value::Str("Pair".into())),
        (
            "wire-data",
            Value::List(vec![Value::Int(256), Value::Str("x".into())]),
        ),
        ("wire-data", Value::List(vec![Value::Int(1), Value::Int(2)])),
        ("unexpected", Value::Null),
    ] {
        let mut bad = fields.clone();
        bad.insert(name, value);
        assert!(WireResult::<Choice, String>::from_bytes(&success(Value::Map(bad))).is_none());
    }
    let mut missing = fields;
    missing.remove("wire-data");
    assert!(WireResult::<Choice, String>::from_bytes(&success(Value::Map(missing))).is_none());
    let tuple = [ValueRef::Int(1), ValueRef::Str("x")];
    let duplicate = [
        ("case", ValueRef::Str("pair-v2")),
        ("case", ValueRef::Str("pair-v2")),
        ("wire-data", ValueRef::List(&tuple)),
    ];
    assert!(!Choice::canonical(&ValueRef::Map(MapRef(&duplicate))));
    let duplicate = [
        ("case", ValueRef::Str("pair-v2")),
        ("wire-data", ValueRef::List(&tuple)),
        ("wire-data", ValueRef::List(&tuple)),
    ];
    assert!(!Choice::canonical(&ValueRef::Map(MapRef(&duplicate))));
}
