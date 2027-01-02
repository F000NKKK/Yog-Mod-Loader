use yog_data::{
    nbt::{NbtCompound, NbtList, NbtReadLimits, NbtTag, NbtValue, write_network},
    snbt::{
        SnbtErrorKind, SnbtWriteError, read_modern_value, read_value, write_modern_value,
        write_value,
    },
};

// Captured from the official Java Edition 1.21.5 server's TagParser with
// NbtOps and NbtIo.writeAnyTag, using a single field compound {v:<literal>}.
// Server SHA-1 e6ec2f64e6080b9b5d9b471b291c33cc7f509733.
// The fixture contains our synthetic inputs, exact binary outputs or ERROR.
#[test]
fn modern_literals_match_minecraft_wire_bytes() {
    let limits = NbtReadLimits::default();
    let mut mismatches = Vec::new();
    for row in include_str!("fixtures/snbt_1_21_5.tsv").lines() {
        let (source, expected) = row.split_once('\t').unwrap();
        let parsed = read_modern_value(&format!("{{v:{source}}}"), limits);
        match (parsed, expected) {
            (Err(_), "ERROR") => {}
            (Ok(NbtValue::Compound(fields)), expected) => {
                let wire = write_network(&fields).unwrap();
                let actual = wire.iter().map(|b| format!("{b:02x}")).collect::<String>();
                if actual != expected {
                    mismatches.push(format!("{source}: expected {expected}, got {actual}"));
                }
            }
            (other, expected) => {
                mismatches.push(format!("{source}: expected {expected}, got {other:?}"))
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn classic_dialect_is_not_silently_changed() {
    let limits = NbtReadLimits::default();
    assert_eq!(
        read_value("0xFF", limits).unwrap(),
        NbtValue::String("0xFF".into())
    );
    assert_eq!(
        read_modern_value("0xFF", limits).unwrap(),
        NbtValue::Int(255)
    );
    assert_eq!(
        read_value("[1,2b]", limits).unwrap_err().kind,
        SnbtErrorKind::MixedListTypes
    );
    assert!(read_modern_value("[1,2b]", limits).is_ok());
    // Modern data cannot represent unpaired UTF-16 in our UTF-8 model.
    assert!(read_modern_value(r#""\uD800""#, limits).is_err());
}

#[test]
fn wrappers_are_counted_and_physical_depth_is_bounded() {
    // The logical list and its two numbers are three values. Its binary
    // mixed-list representation requires two additional wrapper compounds.
    let source = "[1,2b]";
    for max_values in [3, 4] {
        assert_eq!(
            read_modern_value(
                source,
                NbtReadLimits {
                    max_bytes: source.len(),
                    max_values
                }
            )
            .unwrap_err()
            .kind,
            SnbtErrorKind::ValueLimit
        );
    }
    assert!(
        read_modern_value(
            source,
            NbtReadLimits {
                max_bytes: source.len(),
                max_values: 5
            }
        )
        .is_ok()
    );
    let nested = format!("{}[1,2b]{}", "[".repeat(510), "]".repeat(510));
    assert_eq!(
        read_modern_value(&nested, NbtReadLimits::default())
            .unwrap_err()
            .kind,
        SnbtErrorKind::DepthLimit
    );
}

#[test]
fn modern_writer_restores_every_accepted_minecraft_fixture() {
    let limits = NbtReadLimits::default();
    let mut checked = 0;
    for row in include_str!("fixtures/snbt_1_21_5.tsv").lines() {
        let (source, expected) = row.split_once('\t').unwrap();
        if expected == "ERROR" {
            continue;
        }
        let value = read_modern_value(&format!("{{v:{source}}}"), limits).unwrap();
        let text = write_modern_value(&value).unwrap();
        let NbtValue::Compound(fields) = read_modern_value(&text, limits).unwrap() else {
            panic!("compound expected: {text}");
        };
        let wire = write_network(&fields).unwrap();
        let actual = wire.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(actual, expected, "{source} -> {text}");
        checked += 1;
    }
    assert_eq!(checked, 96);
}

#[test]
fn modern_writer_hides_mixed_list_wire_wrappers_at_every_depth() {
    let limits = NbtReadLimits::default();
    let source = r#"{x:[1b,["a",3L],{nested:[{},[I;1,2],true]}]}"#;
    let value = read_modern_value(source, limits).unwrap();
    let modern = write_modern_value(&value).unwrap();
    assert!(!modern.contains(r#""""#), "{modern}");
    let classic = write_value(&value).unwrap();
    assert!(classic.contains(r#""""#), "{classic}");
    assert_eq!(read_modern_value(&modern, limits).unwrap(), value);
    assert_eq!(read_value(&classic, limits).unwrap(), value);
}

#[test]
fn modern_writer_rejects_noncanonical_wrappers_and_empty_keys() {
    let wrap = |value| NbtValue::Compound(NbtCompound::from([(String::new(), value)]));
    let single =
        NbtValue::List(NbtList::new(NbtTag::Compound, vec![wrap(NbtValue::Int(1))]).unwrap());
    assert_eq!(
        write_modern_value(&single),
        Err(SnbtWriteError::NonCanonicalList)
    );
    let empty_key = wrap(NbtValue::Int(1));
    assert_eq!(
        write_modern_value(&empty_key),
        Err(SnbtWriteError::EmptyKey)
    );
    let invalid = NbtValue::List(
        NbtList::new(
            NbtTag::Compound,
            vec![
                wrap(NbtValue::Compound(NbtCompound::new())),
                wrap(NbtValue::Int(1)),
            ],
        )
        .unwrap(),
    );
    assert_eq!(write_modern_value(&invalid), Err(SnbtWriteError::EmptyKey));
}

#[test]
fn modern_writer_preserves_controls_and_physical_depth() {
    let source = NbtValue::String("\0\n\r\t\u{0085}😀".into());
    let text = write_modern_value(&source).unwrap();
    assert!(!text.chars().any(char::is_control));
    assert_eq!(
        read_modern_value(&text, NbtReadLimits::default()).unwrap(),
        source
    );

    let mut value = NbtValue::IntArray(vec![1]);
    for _ in 0..511 {
        value = NbtValue::List(NbtList::new(value.tag(), vec![value]).unwrap());
    }
    assert_eq!(write_modern_value(&value), Err(SnbtWriteError::DepthLimit));
}
