//! Events round-trip through their bytes; the Java events are current.

use yog_core::BlockPos;

use crate::*;

#[test]
fn an_event_round_trips_through_its_bytes() {
    let e = block::Break {
        player_name: "Steve".into(),
        block_id: "minecraft:stone".into(),
        pos: BlockPos { x: 1, y: -2, z: 3 },
        dimension: "minecraft:overworld".into(),
    };
    let back = block::Break::from_bytes(&e.to_bytes()).expect("reads back");
    assert_eq!(
        (back.player_name, back.block_id, back.pos, back.dimension),
        (e.player_name, e.block_id, e.pos, e.dimension)
    );
    assert_eq!(block::Break::ADDRESS, "yog:event/block/break");
    assert_eq!(block::Break::PRE, Some("yog:event/block/break/pre"));
}

#[test]
fn the_java_messages_are_current() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let api = root.join("java-api/src/main/java/dev/yog/bus");
    let host = root.join("java-common/src/main/java/dev/yog/bus");
    for (side, class, text) in java::files(java::PACKAGE) {
        let dir = match side {
            java::Side::Api => &api,
            java::Side::Host => &host,
        };
        let Ok(on_disk) = std::fs::read_to_string(dir.join(format!("{class}.java"))) else {
            return;
        };
        assert!(
            on_disk == text,
            "{}/{class}.java is stale: cargo run -p yog-event --bin yog-event-export -- {} {} {}",
            dir.display(),
            api.display(),
            host.display(),
            java::PACKAGE
        );
    }
}

#[test]
fn a_keyed_event_names_its_key_field_and_branches_by_it() {
    assert_eq!(entity::game::Tick::KEY, Some("entity_type"));
    assert_eq!(block::Break::KEY, None);
    assert_eq!(
        keyed(entity::game::Tick::ADDRESS, "mymod:golem"),
        "yog:event/entity/game/tick/mymod:golem"
    );
}

#[test]
fn a_keyed_service_goes_to_its_keys_branch() {
    let insert = block::Insert {
        block_id: "mymod:crate".into(),
        pos: BlockPos { x: 0, y: 64, z: 0 },
        dimension: "minecraft:overworld".into(),
        item_id: "minecraft:stone".into(),
        count: 1,
        nbt: String::new(),
        simulate: true,
    };
    assert_eq!(insert.key(), Some("mymod:crate"));
    assert_eq!(insert.target(), "yog:block/insert/mymod:crate");
    assert!(
        services()
            .iter()
            .any(|s| s.domain == "block" && s.name == "Insert")
    );
}

/// A message's address is its target's atom: an unkeyed type's kept once,
/// a keyed one's its branch's, every time.
#[test]
fn addresses_are_their_targets_atoms() {
    let insert = |block: &str| block::Insert {
        block_id: block.into(),
        pos: BlockPos { x: 0, y: 64, z: 0 },
        dimension: "minecraft:overworld".into(),
        item_id: "minecraft:stone".into(),
        count: 1,
        nbt: String::new(),
        simulate: true,
    };
    for block in ["mymod:crate", "mymod:barrel"] {
        let i = insert(block);
        assert_eq!(i.address(), crate::resolve(&i.target()));
    }
    assert_ne!(
        insert("mymod:crate").address(),
        insert("mymod:barrel").address()
    );
    let give = crate::player::GiveItem {
        player: "Steve".into(),
        item: "minecraft:diamond".into(),
        count: 1,
    };
    assert_eq!(
        (give.address(), give.address()),
        (
            crate::resolve(&give.target()),
            crate::resolve(&give.target())
        )
    );
    assert_eq!(crate::resolve(""), crate::NO_ADDRESS);
}

/// With no bus reached, actions answer their replies' defaults — through a
/// function or a handle alike.
#[test]
fn actions_answer_defaults_without_a_bus() {
    use crate::{Player, World, entity, player};
    assert!(!player::give_item("Steve", "minecraft:diamond", 1u32));
    assert!(!Player::new("Steve").give_item("minecraft:diamond", 1u32));
    assert_eq!(Player::new("Steve").entity(), None);
    assert_eq!(entity::position("u"), None);
    assert_eq!(World::overworld().get_block(BlockPos::new(0, 0, 0)), None);
    assert!(
        World::overworld()
            .scan_region(BlockPos::new(0, 0, 0), BlockPos::new(1, 1, 1))
            .is_empty()
    );
}

#[test]
fn narrow_integer_validation_excludes_full_width_and_unsigned_bit_carriers() {
    use yog_data::Schema;
    for (shape, expected) in [
        (i8::shape(), Some((-128, 127))),
        (u8::shape(), Some((0, 255))),
        (i16::shape(), Some((-32768, 32767))),
        (u16::shape(), Some((0, 65535))),
        (u32::shape(), Some((0, 4294967295))),
        (i32::shape(), None),
        (i64::shape(), None),
        (u64::shape(), None),
        (usize::shape(), None),
        (bool::shape(), None),
    ] {
        assert_eq!(bounded_integer(&shape), expected);
    }
}

#[test]
fn typed_stack_services_preserve_owned_values_in_requests_and_replies() {
    use yog_data::{DataKind, DataList, DataValue};
    let value = DataValue::Compound(
        [
            (
                "@text".into(),
                DataValue::String("@item:not_a_reference".into()),
            ),
            (
                "number".into(),
                DataValue::Double(f64::from_bits(0xfff8_0000_0000_1234)),
            ),
            ("array".into(), DataValue::ByteArray(vec![-128, 0, 127])),
            (
                "empty".into(),
                DataValue::List(DataList::new(DataKind::Long, vec![]).unwrap()),
            ),
        ]
        .into(),
    );
    let main = player::SetHeldItemCustomData {
        player: "Steve".into(),
        value: value.clone(),
    };
    let off = player::SetOffhandItemCustomData {
        player: "Steve".into(),
        value: value.clone(),
    };
    assert_eq!(main.to_bytes(), off.to_bytes());
    assert_eq!(
        player::SetHeldItemCustomData::from_bytes(&main.to_bytes())
            .unwrap()
            .value,
        value
    );
    assert_eq!(
        player::SetOffhandItemCustomData::from_bytes(&off.to_bytes())
            .unwrap()
            .value,
        value
    );
    type Reply = <player::HeldItemCustomData as Service>::Reply;
    assert_eq!(
        Reply::from_bytes(&Some(value.clone()).to_bytes()),
        Some(Some(value))
    );
    assert_eq!(Reply::from_bytes(&Reply::None.to_bytes()), Some(None));
}

#[test]
fn typed_stack_service_frames_use_the_canonical_ydata_body() {
    use yog_data::{DataLimits, DataValue, binary, frame::Packer, nbt};
    let corpus = include_str!("../../../yog-data/tests/fixtures/nbt_ydata.tsv");
    let unhex = |text: &str| -> Vec<u8> {
        text.as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    };
    for line in corpus.lines() {
        let (raw, document) = line.split_once('\t').unwrap();
        let value =
            DataValue::Compound(nbt::read_network(&unhex(raw), DataLimits::default()).unwrap());
        let document = unhex(document);
        let body = &document[binary::MAGIC.len() + 1..];
        let mut request = Packer::new();
        let at = request.begin();
        request.put_str("Steve");
        request.put_bytes(body);
        request.end(at);
        assert_eq!(
            player::SetHeldItemCustomData {
                player: "Steve".into(),
                value: value.clone()
            }
            .to_bytes(),
            request.finish()
        );
        let mut reply = Packer::new();
        reply.put_bool(true);
        reply.put_bytes(body);
        assert_eq!(Some(value).to_bytes(), reply.finish());
    }
}
