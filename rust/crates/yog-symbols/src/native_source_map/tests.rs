use super::*;

#[test]
fn frame_rejects_truncation_wrong_magic_invalid_utf8_and_multiple_payloads() {
    let mut framed = ids::SOURCE_MAP_MAGIC.to_vec();
    framed.extend(2u32.to_le_bytes());
    framed.extend(b"{}");
    assert_eq!(payload(&framed).unwrap(), "{}");
    assert!(payload(&framed[..13]).is_err());
    let mut wrong = framed.clone();
    wrong[0] = 0;
    assert!(payload(&wrong).is_err());
    wrong = framed.clone();
    wrong[12] = 255;
    assert!(payload(&wrong).is_err());
    framed.push(0);
    assert_eq!(payload(&framed).unwrap(), "{}");
    framed.extend(ids::SOURCE_MAP_MAGIC);
    assert!(payload(&framed).is_err());
}
