use yog_data::{
    nbt::{NbtList, NbtReadLimits, NbtTag, NbtValue, read_named, write_named},
    snbt::{SnbtErrorKind, SnbtWriteError, read_value, write_value},
};

#[test]
fn text_and_binary_share_every_payload_type() {
    let source = r#"{byte:-128b,short:32767s,int:-2147483648,long:9223372036854775807L,float:-0.0f,double:1.25e-100d,bytes:[B;-128b,0b,127b],string:'玩家🌍\'\\',list:[1s,-2s],nested:{flag:TRUE},ints:[I;-2147483648,2147483647],longs:[L;-9223372036854775808L,9223372036854775807L],empty:[],dupe:1,dupe:2}"#;
    let NbtValue::Compound(fields) = parse(source).unwrap() else {
        panic!("expected compound")
    };
    assert_eq!(fields["byte"], NbtValue::Byte(i8::MIN));
    assert_eq!(fields["short"], NbtValue::Short(i16::MAX));
    assert_eq!(fields["int"], NbtValue::Int(i32::MIN));
    assert_eq!(fields["long"], NbtValue::Long(i64::MAX));
    assert_eq!(fields["string"], NbtValue::String("玩家🌍'\\".into()));
    assert_eq!(
        fields["bytes"],
        NbtValue::ByteArray(vec![i8::MIN, 0, i8::MAX])
    );
    assert_eq!(fields["ints"], NbtValue::IntArray(vec![i32::MIN, i32::MAX]));
    assert_eq!(
        fields["longs"],
        NbtValue::LongArray(vec![i64::MIN, i64::MAX])
    );
    assert_eq!(fields["dupe"], NbtValue::Int(2));
    let wire = write_named("root", &fields).unwrap();
    let (_, decoded) = read_named(&wire, NbtReadLimits::default()).unwrap();
    let text = write_value(&NbtValue::Compound(decoded)).unwrap();
    let NbtValue::Compound(roundtrip) = parse(&text).unwrap() else {
        panic!("expected compound")
    };
    assert_eq!(write_named("root", &roundtrip).unwrap(), wire);
}

#[test]
fn finite_float_bits_survive_text() {
    for bits in [
        0, 0x80000000, 1, 0x80000001, 0x7f7fffff, 0xff7fffff, 0x3f800001,
    ] {
        let source = NbtValue::Float(f32::from_bits(bits));
        let NbtValue::Float(decoded) = parse(&write_value(&source).unwrap()).unwrap() else {
            panic!("wrong float tag")
        };
        assert_eq!(decoded.to_bits(), bits);
    }
    for bits in [
        0,
        0x8000000000000000,
        1,
        0x8000000000000001,
        0x7fefffffffffffff,
        0xffefffffffffffff,
        0x3ff0000000000001,
    ] {
        let source = NbtValue::Double(f64::from_bits(bits));
        let NbtValue::Double(decoded) = parse(&write_value(&source).unwrap()).unwrap() else {
            panic!("wrong double tag")
        };
        assert_eq!(decoded.to_bits(), bits);
    }
}

#[test]
fn rejects_unrepresentable_values_without_silent_loss() {
    for text in ["[1,2b]", "[B;1]", "[I;1L]", "[L;1s]"] {
        assert_eq!(parse(text).unwrap_err().kind, SnbtErrorKind::MixedListTypes);
    }
    for text in ["", "{a:}", "{a:1]", "[1 2]", "1 2", "'bad\\q'", "{}tail"] {
        assert!(parse(text).is_err(), "{text}");
    }
    for value in [
        NbtValue::Float(f32::NAN),
        NbtValue::Float(f32::INFINITY),
        NbtValue::Double(f64::NEG_INFINITY),
    ] {
        assert_eq!(write_value(&value), Err(SnbtWriteError::NonFiniteNumber));
    }
    let list = NbtValue::List(NbtList::new(NbtTag::Int, vec![]).unwrap());
    assert_eq!(write_value(&list), Err(SnbtWriteError::TypedEmptyList));
}

#[test]
fn text_tokens_do_not_change_type_implicitly() {
    for text in [
        "hello",
        "001",
        "128b",
        "2147483648",
        "'1b'",
        "\"true\"",
        "1.2.3",
        "NaNf",
    ] {
        assert!(matches!(parse(text), Ok(NbtValue::String(_))), "{text}");
    }
    assert_eq!(parse("false").unwrap(), NbtValue::Byte(0));
    assert_eq!(parse("+1").unwrap(), NbtValue::Int(1));
    assert_eq!(parse("1e2").unwrap(), NbtValue::Double(100.0));
    assert_eq!(parse("[B;]").unwrap(), NbtValue::ByteArray(vec![]));
    assert_eq!(parse("[I;]").unwrap(), NbtValue::IntArray(vec![]));
    assert_eq!(parse("[L;]").unwrap(), NbtValue::LongArray(vec![]));
}

#[test]
fn recursive_limit_is_checked_before_descent() {
    let text = format!("{}1{}", "[".repeat(513), "]".repeat(513));
    assert_eq!(parse(&text).unwrap_err().kind, SnbtErrorKind::DepthLimit);
}

fn parse(source: &str) -> Result<NbtValue, yog_data::snbt::SnbtError> {
    read_value(source, NbtReadLimits::default())
}

#[test]
fn typed_text_has_the_same_resource_budget_contract_as_binary() {
    let source = "{a:[1,2],b:3}";
    for (limits, expected) in [
        (
            NbtReadLimits {
                max_bytes: source.len() - 1,
                max_values: 5,
            },
            SnbtErrorKind::ByteLimit,
        ),
        (
            NbtReadLimits {
                max_bytes: source.len(),
                max_values: 4,
            },
            SnbtErrorKind::ValueLimit,
        ),
    ] {
        assert_eq!(read_value(source, limits).unwrap_err().kind, expected);
    }
    assert!(
        read_value(
            source,
            NbtReadLimits {
                max_bytes: source.len(),
                max_values: 5
            }
        )
        .is_ok()
    );
}
