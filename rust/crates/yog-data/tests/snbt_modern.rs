use yog_data::{
    nbt::{NbtReadLimits, NbtValue, write_network},
    snbt::{SnbtErrorKind, read_modern_value, read_value},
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
