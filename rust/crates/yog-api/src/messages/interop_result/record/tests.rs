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
