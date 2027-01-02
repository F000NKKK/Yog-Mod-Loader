use yog_data::{
    nbt::{
        NbtCompound, NbtCompoundEncoding as Encoding, NbtCompoundError, NbtReadLimits, NbtValue,
    },
    snbt::{SnbtErrorKind, SnbtWriteError},
};

#[test]
fn all_encodings_share_the_actual_minecraft_compound() {
    let limits = NbtReadLimits::default();
    let mut checked = 0;
    for row in include_str!("fixtures/snbt_1_21_5.tsv").lines() {
        let (source, expected) = row.split_once('\t').unwrap();
        if expected == "ERROR" {
            continue;
        }
        let (pairs, remainder) = expected.as_bytes().as_chunks::<2>();
        assert!(remainder.is_empty());
        let wire: Vec<u8> = pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let fields = Encoding::Network.read(&wire, limits).unwrap();
        let modern = Encoding::ModernSnbt
            .read(format!("{{v:{source}}}").as_bytes(), limits)
            .unwrap();
        assert_eq!(modern, fields, "{source}");
        for encoding in [
            Encoding::Network,
            Encoding::ClassicSnbt,
            Encoding::ModernSnbt,
        ] {
            let encoded = encoding.write(&fields).unwrap();
            let decoded = encoding.read(&encoded, limits).unwrap();
            assert_eq!(
                Encoding::Network.write(&decoded).unwrap(),
                wire,
                "{source} {encoding:?}"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 96);
}

#[test]
fn encoding_selection_never_guesses_or_changes_a_number() {
    let limits = NbtReadLimits::default();
    assert_eq!(
        Encoding::ClassicSnbt.read(b"{x:0xFF}", limits).unwrap()["x"],
        NbtValue::String("0xFF".into())
    );
    assert_eq!(
        Encoding::ModernSnbt.read(b"{x:0xFF}", limits).unwrap()["x"],
        NbtValue::Int(255)
    );
    assert!(matches!(
        Encoding::Network.read(b"{}", limits),
        Err(NbtCompoundError::Binary(_))
    ));
    assert!(matches!(
        Encoding::ModernSnbt.read(&[0x0a, 0x00], limits),
        Err(NbtCompoundError::TextRead(_))
    ));
}

#[test]
fn malformed_text_noncompound_roots_and_limits_keep_typed_errors() {
    for encoding in [Encoding::ClassicSnbt, Encoding::ModernSnbt] {
        let limits = NbtReadLimits::default();
        for source in [b"[]".as_slice(), b"  42", b"\"value\""] {
            assert!(matches!(
                encoding.read(source, limits),
                Err(NbtCompoundError::TextRead(error)) if error.kind == SnbtErrorKind::ExpectedCompound
            ));
        }
        assert!(matches!(
            encoding.read(&[0xff], limits),
            Err(NbtCompoundError::InvalidUtf8(_))
        ));
        assert!(matches!(
            encoding.read(&[0xff], NbtReadLimits { max_bytes: 0, ..limits }),
            Err(NbtCompoundError::TextRead(error)) if error.kind == SnbtErrorKind::ByteLimit
        ));
        assert!(matches!(
            encoding.read(b"{x:1}", NbtReadLimits { max_values: 1, ..limits }),
            Err(NbtCompoundError::TextRead(error)) if error.kind == SnbtErrorKind::ValueLimit
        ));
        assert!(matches!(
            encoding.read(b"{x:1}{}", limits),
            Err(NbtCompoundError::TextRead(_))
        ));
    }
}

#[test]
fn unrepresentable_text_never_discards_binary_payloads() {
    let values = NbtCompound::from([(
        "v".into(),
        NbtValue::Double(f64::from_bits(0x7ff8_0000_0000_0001)),
    )]);
    let binary = Encoding::Network.write(&values).unwrap();
    let decoded = Encoding::Network
        .read(&binary, NbtReadLimits::default())
        .unwrap();
    assert_eq!(Encoding::Network.write(&decoded).unwrap(), binary);
    for encoding in [Encoding::ClassicSnbt, Encoding::ModernSnbt] {
        assert_eq!(
            encoding.write(&values),
            Err(NbtCompoundError::TextWrite(SnbtWriteError::NonFiniteNumber))
        );
    }
}

#[test]
fn encoding_borrowed_compounds_matches_value_writer_at_depth_limit() {
    let mut value = NbtValue::Int(1);
    for _ in 0..511 {
        value = NbtValue::Compound(NbtCompound::from([("x".into(), value)]));
    }
    let NbtValue::Compound(fields) = value else {
        unreachable!()
    };
    let limits = NbtReadLimits::default();
    for encoding in [Encoding::ClassicSnbt, Encoding::ModernSnbt] {
        let text = encoding.write(&fields).unwrap();
        assert_eq!(encoding.read(&text, limits).unwrap(), fields);
        let deeper = NbtCompound::from([("x".into(), NbtValue::Compound(fields.clone()))]);
        assert_eq!(
            encoding.write(&deeper),
            Err(NbtCompoundError::TextWrite(SnbtWriteError::DepthLimit))
        );
    }
}
