use super::*;
use yog_event::Message;

fn decoded<T: ExportResultScalar, E: ExportResultScalar>(result: Result<T, E>) -> Result<T, E> {
    WireResult::<T, E>::from_bytes(&result.to_bytes())
        .expect("canonical Result")
        .0
}

#[test]
fn canonical_result_preserves_scalar_widths_and_text() {
    assert_eq!(decoded(Ok::<_, String>(i8::MIN)), Ok(i8::MIN));
    assert_eq!(decoded(Ok::<_, String>(i16::MIN)), Ok(i16::MIN));
    assert_eq!(decoded(Ok::<_, String>(i32::MIN)), Ok(i32::MIN));
    assert_eq!(decoded(Ok::<_, String>(i64::MIN)), Ok(i64::MIN));
    assert_eq!(decoded(Ok::<_, String>(u8::MAX)), Ok(u8::MAX));
    assert_eq!(decoded(Ok::<_, String>(u16::MAX)), Ok(u16::MAX));
    assert_eq!(decoded(Ok::<_, String>(u32::MAX)), Ok(u32::MAX));
    assert_eq!(decoded(Ok::<_, String>(u64::MAX)), Ok(u64::MAX));
    assert_eq!(decoded(Ok::<_, String>(true)), Ok(true));
    assert_eq!(decoded(Ok::<_, String>(())), Ok(()));
    assert_eq!(
        decoded(Err::<u8, _>("@世界🌍".to_owned())),
        Err("@世界🌍".to_owned())
    );
    assert_eq!(
        decoded(Ok::<_, String>(-0.0f32)).unwrap().to_bits(),
        (-0.0f32).to_bits()
    );
    assert_eq!(decoded(Err::<u8, _>(f64::INFINITY)), Err(f64::INFINITY));
}

#[test]
fn malformed_tagged_result_never_looks_like_a_valid_reply() {
    let bad = [
        Value::Bool(true),
        Value::Map(Default::default()),
        Value::Map(
            [("unknown".to_owned(), Value::Int(1))]
                .into_iter()
                .collect(),
        ),
        Value::Map(
            [
                (RESULT_OK.to_owned(), Value::Int(1)),
                (RESULT_ERR.to_owned(), Value::Str("x".into())),
            ]
            .into_iter()
            .collect(),
        ),
        Value::Map(
            [(RESULT_OK.to_owned(), Value::Int(256))]
                .into_iter()
                .collect(),
        ),
        Value::Map(
            [(RESULT_OK.to_owned(), Value::Float(1.0))]
                .into_iter()
                .collect(),
        ),
        Value::Map([(RESULT_OK.to_owned(), Value::Null)].into_iter().collect()),
        Value::Map(
            [(RESULT_ERR.to_owned(), Value::Str("@unescaped".into()))]
                .into_iter()
                .collect(),
        ),
    ];
    for value in bad {
        assert!(
            WireResult::<u8, String>::from_bytes(&value.to_bytes()).is_none(),
            "{value:?}"
        );
    }
    let unit = Value::Map(
        [(RESULT_OK.to_owned(), Value::Bool(true))]
            .into_iter()
            .collect(),
    );
    assert!(WireResult::<(), String>::from_bytes(&unit.to_bytes()).is_none());
}

#[test]
fn nullable_success_is_not_a_transport_failure_or_business_error() {
    assert_eq!(decoded(Ok::<_, String>(Some(u64::MAX))), Ok(Some(u64::MAX)));
    assert_eq!(decoded(Ok::<Option<u8>, String>(None)), Ok(None));
    assert_eq!(decoded(Ok::<_, String>(Some(false))), Ok(Some(false)));
    assert_eq!(decoded(Ok::<_, String>(Some(0u8))), Ok(Some(0)));
    assert_eq!(
        decoded(Err::<Option<u8>, _>("".to_owned())),
        Err(String::new())
    );
    assert_eq!(
        decoded(Ok::<_, String>(Some(-0.0f32)))
            .unwrap()
            .unwrap()
            .to_bits(),
        (-0.0f32).to_bits()
    );
    for bad in [
        Value::Int(256),
        Value::Float(1.0),
        Value::Bool(true),
        Value::Map(Default::default()),
    ] {
        let reply = Value::Map([(RESULT_OK.to_owned(), bad)].into_iter().collect());
        assert!(WireResult::<Option<u8>, String>::from_bytes(&reply.to_bytes()).is_none());
    }
}

#[test]
fn canonical_tuple_reply_validates_each_position() {
    assert_eq!(
        decoded(Ok::<_, String>((u8::MAX, u64::MAX))),
        Ok((255, u64::MAX))
    );
    assert_eq!(
        decoded(Ok::<_, String>((true, "@x".to_owned(), i16::MIN))),
        Ok((true, "@x".to_owned(), i16::MIN))
    );
    let data = (
        Some(u64::MAX),
        vec![(true, -1i8)],
        (1u16, "🌍".to_owned()),
        None::<bool>,
    );
    assert_eq!(decoded(Ok::<_, String>(data.clone())), Ok(data));
    let bad = [
        vec![Value::Int(1)],
        vec![Value::Int(1), Value::Int(2), Value::Int(3)],
        vec![Value::Int(256), Value::Int(2)],
        vec![Value::Float(1.0), Value::Int(2)],
        vec![Value::Bool(true), Value::Int(2)],
        vec![Value::Int(1), Value::Null],
    ];
    for values in bad {
        let reply = Value::Map(
            [(RESULT_OK.to_owned(), Value::List(values))]
                .into_iter()
                .collect(),
        );
        assert!(WireResult::<(u8, u64), String>::from_bytes(&reply.to_bytes()).is_none());
    }
    assert!(
        decoded(Ok::<_, String>(None::<(u8, u64)>))
            .unwrap()
            .is_none()
    );
    assert!(!<Option<Option<u8>> as ExportResultValue>::canonical(
        &ValueRef::Null
    ));
    assert!(!<Option<()> as ExportResultValue>::canonical(
        &ValueRef::Null
    ));
}

#[test]
fn canonical_dictionary_results_preserve_exact_keys_and_nested_values() {
    use std::collections::{BTreeMap, HashMap};
    let value = BTreeMap::from([
        ("comment".to_owned(), Some(vec![None, Some(u64::MAX)])),
        ("_".to_owned(), None),
        ("$".to_owned(), Some(vec![])),
        ("世界🌍".to_owned(), Some(vec![Some(0)])),
    ]);
    assert_eq!(decoded(Ok::<_, String>(value.clone())), Ok(value.clone()));
    let hash: HashMap<_, _> = value.into_iter().collect();
    assert_eq!(decoded(Ok::<_, String>(hash.clone())), Ok(hash));
    for payload in [
        Value::Bool(true),
        Value::List(vec![Value::Int(1)]),
        Value::Map(
            [("comment".to_owned(), Value::List(vec![Value::Bool(true)]))]
                .into_iter()
                .collect(),
        ),
    ] {
        let reply = Value::Map([(RESULT_OK.to_owned(), payload)].into_iter().collect());
        assert!(
            WireResult::<HashMap<String, Option<Vec<Option<u64>>>>, String>::from_bytes(
                &reply.to_bytes()
            )
            .is_none()
        );
    }
}
