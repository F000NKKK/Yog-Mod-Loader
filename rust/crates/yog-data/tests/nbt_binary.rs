use yog_data::nbt::{
    NbtCompound, NbtErrorKind, NbtList, NbtReadLimits, NbtTag, NbtValue, read_named, read_network,
    write_named, write_network,
};

fn all_types() -> NbtCompound {
    [
        ("byte", NbtValue::Byte(i8::MIN)),
        ("short", NbtValue::Short(i16::MIN)),
        ("int", NbtValue::Int(i32::MIN)),
        ("long", NbtValue::Long(i64::MAX)),
        ("float", NbtValue::Float(-0.0)),
        ("double", NbtValue::Double(f64::INFINITY)),
        ("bytes", NbtValue::ByteArray(vec![i8::MIN, 0, i8::MAX])),
        ("string", NbtValue::String("a\0é玩家🌍".into())),
        (
            "list",
            NbtValue::List(
                NbtList::new(NbtTag::Short, vec![NbtValue::Short(1), NbtValue::Short(-2)]).unwrap(),
            ),
        ),
        (
            "nested",
            NbtValue::Compound([("x".into(), NbtValue::Double(-1.25))].into()),
        ),
        ("ints", NbtValue::IntArray(vec![i32::MIN, 0, i32::MAX])),
        ("longs", NbtValue::LongArray(vec![i64::MIN, 0, i64::MAX])),
        (
            "empty",
            NbtValue::List(NbtList::new(NbtTag::Compound, vec![]).unwrap()),
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect()
}

#[test]
fn roundtrips_every_tag_and_both_root_forms() {
    let source = all_types();
    let named = write_named("root🌍", &source).unwrap();
    let anonymous = write_network(&source).unwrap();
    let (name, decoded) = read_named(&named, NbtReadLimits::default()).unwrap();
    assert_eq!(name, "root🌍");
    assert_eq!(decoded, source);
    assert_eq!(
        read_network(&anonymous, NbtReadLimits::default()).unwrap(),
        source
    );
    assert_eq!(write_network(&decoded).unwrap(), anonymous);
    assert_eq!(write_named(&name, &decoded).unwrap(), named);
    let NbtValue::Float(value) = decoded["float"] else {
        panic!("float type")
    };
    assert_eq!(value.to_bits(), (-0.0f32).to_bits());
    assert_eq!(write_named("", &NbtCompound::new()).unwrap(), [10, 0, 0, 0]);
    assert_eq!(write_network(&NbtCompound::new()).unwrap(), [10, 0]);
}

#[test]
fn exact_java_modified_utf8_wire_and_utf16_limit() {
    // Java DataOutput.writeUTF encodes NUL as C0 80, and astral characters
    // as the two UTF-16 surrogate code units, not four UTF-8 bytes.
    let bytes = [
        10, 0, 1, b'r', 8, 0, 1, b's', 0, 11, b'A', 0xc0, 0x80, 0xc3, 0xa9, 0xed, 0xa0, 0xbc, 0xed,
        0xbc, 0x8d, 0,
    ];
    let value = NbtValue::String("A\0é🌍".into());
    let source = NbtCompound::from([("s".into(), value)]);
    assert_eq!(write_named("r", &source).unwrap(), bytes);
    assert_eq!(
        read_named(&bytes, NbtReadLimits::default()).unwrap(),
        ("r".into(), source)
    );

    let empty = NbtCompound::new();
    let prefix = "🌍".repeat(10_922);
    assert!(write_named(&(prefix.clone() + "abc"), &empty).is_ok());
    assert_eq!(
        write_named(&(prefix + "abcd"), &empty).unwrap_err().kind,
        NbtErrorKind::InvalidString
    );
    for invalid in [
        vec![0],
        vec![0xc1, 0x81],
        vec![0xed, 0xa0, 0xbc],       // unpaired high surrogate
        vec![0xf0, 0x9f, 0x8c, 0x8d], // ordinary UTF-8, not MUTF-8
        vec![0xe0, 0x80, 0x80],
    ] {
        let mut wire = vec![10, 8, 0, 1, b'x', 0, invalid.len() as u8];
        wire.extend(invalid);
        wire.push(0);
        assert_eq!(
            read_network(&wire, NbtReadLimits::default())
                .unwrap_err()
                .kind,
            NbtErrorKind::InvalidString
        );
    }
}

#[test]
fn rejects_truncation_bad_lengths_tags_heterogeneity_and_trailing_bytes() {
    let encoded = write_named("r", &all_types()).unwrap();
    for end in 0..encoded.len() {
        assert!(
            read_named(&encoded[..end], NbtReadLimits::default()).is_err(),
            "prefix {end}"
        );
    }
    let mut extra = encoded;
    extra.push(0);
    assert_eq!(
        read_named(&extra, NbtReadLimits::default())
            .unwrap_err()
            .kind,
        NbtErrorKind::TrailingInput
    );
    for (wire, expected) in [
        (vec![10, 14], NbtErrorKind::InvalidTag),
        (vec![3, 0], NbtErrorKind::ExpectedCompound),
        (
            vec![10, 7, 0, 0, 255, 255, 255, 255, 0],
            NbtErrorKind::InvalidLength,
        ),
        (
            vec![10, 12, 0, 0, 127, 255, 255, 255, 0],
            NbtErrorKind::UnexpectedEnd,
        ),
        (
            vec![10, 9, 0, 0, 0, 0, 0, 0, 1, 0],
            NbtErrorKind::InvalidList,
        ),
    ] {
        assert_eq!(
            read_network(&wire, NbtReadLimits::default())
                .unwrap_err()
                .kind,
            expected
        );
    }
    assert!(NbtList::new(NbtTag::End, vec![NbtValue::Byte(1)]).is_none());
    assert!(NbtList::new(NbtTag::Byte, vec![NbtValue::Byte(1), NbtValue::Int(1)]).is_none());
    assert!(NbtList::new(NbtTag::End, vec![]).is_some());
}

#[test]
fn budget_checks_before_allocating_and_duplicate_names_are_last_wins() {
    let source = all_types();
    let wire = write_network(&source).unwrap();
    let limits = NbtReadLimits {
        max_bytes: wire.len() - 1,
        max_values: usize::MAX,
    };
    assert_eq!(
        read_network(&wire, limits).unwrap_err().kind,
        NbtErrorKind::ByteLimit
    );
    let limits = NbtReadLimits {
        max_bytes: wire.len(),
        max_values: 2,
    };
    assert_eq!(
        read_network(&wire, limits).unwrap_err().kind,
        NbtErrorKind::ValueLimit
    );
    let wire = [10, 1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0];
    assert_eq!(
        read_network(&wire, NbtReadLimits::default()).unwrap(),
        NbtCompound::from([("x".into(), NbtValue::Byte(2))])
    );
}

#[test]
fn nesting_limit_and_exact_float_payloads() {
    let mut root = NbtCompound::from([
        ("f".into(), NbtValue::Float(f32::from_bits(0x7fc0_1234))),
        (
            "d".into(),
            NbtValue::Double(f64::from_bits(0xfff8_1234_5678_9abc)),
        ),
    ]);
    let bytes = write_network(&root).unwrap();
    assert_eq!(
        write_network(&read_network(&bytes, NbtReadLimits::default()).unwrap()).unwrap(),
        bytes
    );
    for _ in 0..511 {
        root = NbtCompound::from([("x".into(), NbtValue::Compound(root))]);
    }
    let bytes = write_network(&root).unwrap();
    assert!(read_network(&bytes, NbtReadLimits::default()).is_ok());
    root = NbtCompound::from([("x".into(), NbtValue::Compound(root))]);
    assert_eq!(
        write_network(&root).unwrap_err().kind,
        NbtErrorKind::DepthLimit
    );
    let mut wire = vec![10];
    for _ in 0..512 {
        wire.extend([10, 0, 0]);
    }
    wire.extend(std::iter::repeat_n(0, 513));
    assert_eq!(
        read_network(&wire, NbtReadLimits::default())
            .unwrap_err()
            .kind,
        NbtErrorKind::DepthLimit
    );
}

#[test]
fn matches_independent_java_data_output_fixture() {
    // Regenerate with javac/java NbtJavaFixture.java (JDK 21).
    let hex = include_str!("fixtures/nbt_java_named.hex").trim();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
        .collect();
    let source = all_types();
    assert_eq!(write_named("root🌍", &source).unwrap(), bytes);
    assert_eq!(
        read_named(&bytes, NbtReadLimits::default()).unwrap(),
        ("root🌍".into(), source)
    );
}
