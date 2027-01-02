#[allow(non_snake_case)]
pub struct YsDataProbe {
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsDataProbe {
pub fn new() -> Self { Self {  } }
pub fn ys_ReadByte(mut v_value: i8) -> i8 {
/*yog-source:125:129*/ let v_data = ::yog_api::DataValue::Byte(v_value);
/*yog-source:161:167*/ return (match (v_data).try_byte() { Some(value) => value, None => ((0i32) as i8) });
}
pub fn ys_KindByte(mut v_value: i8) -> bool {
/*yog-source:255:259*/ let v_data = ::yog_api::DataValue::Byte(v_value);
/*yog-source:295:300*/ let v_vByte = (v_data).try_byte();
/*yog-source:331:337*/ let v_vShort = (v_data).try_short();
/*yog-source:369:373*/ let v_vInt = (v_data).try_int();
/*yog-source:403:408*/ let v_vLong = (v_data).try_long();
/*yog-source:439:445*/ let v_vFloat = (v_data).try_float();
/*yog-source:477:484*/ let v_vDouble = (v_data).try_double();
/*yog-source:513:519*/ return ((((((v_vByte).is_some() && (v_vShort).is_none()) && (v_vInt).is_none()) && (v_vLong).is_none()) && (v_vFloat).is_none()) && (v_vDouble).is_none());
}
pub fn ys_ReadShort(mut v_value: i16) -> i16 {
/*yog-source:686:690*/ let v_data = ::yog_api::DataValue::Short(v_value);
/*yog-source:722:728*/ return (match (v_data).try_short() { Some(value) => value, None => ((0i32) as i16) });
}
pub fn ys_KindShort(mut v_value: i16) -> bool {
/*yog-source:820:824*/ let v_data = ::yog_api::DataValue::Short(v_value);
/*yog-source:860:865*/ let v_vByte = (v_data).try_byte();
/*yog-source:896:902*/ let v_vShort = (v_data).try_short();
/*yog-source:934:938*/ let v_vInt = (v_data).try_int();
/*yog-source:968:973*/ let v_vLong = (v_data).try_long();
/*yog-source:1004:1010*/ let v_vFloat = (v_data).try_float();
/*yog-source:1042:1049*/ let v_vDouble = (v_data).try_double();
/*yog-source:1078:1084*/ return ((((((v_vByte).is_none() && (v_vShort).is_some()) && (v_vInt).is_none()) && (v_vLong).is_none()) && (v_vFloat).is_none()) && (v_vDouble).is_none());
}
pub fn ys_ReadInt(mut v_value: i32) -> i32 {
/*yog-source:1249:1253*/ let v_data = ::yog_api::DataValue::Int(v_value);
/*yog-source:1285:1291*/ return (match (v_data).try_int() { Some(value) => value, None => 0i32 });
}
pub fn ys_KindInt(mut v_value: i32) -> bool {
/*yog-source:1374:1378*/ let v_data = ::yog_api::DataValue::Int(v_value);
/*yog-source:1414:1419*/ let v_vByte = (v_data).try_byte();
/*yog-source:1450:1456*/ let v_vShort = (v_data).try_short();
/*yog-source:1488:1492*/ let v_vInt = (v_data).try_int();
/*yog-source:1522:1527*/ let v_vLong = (v_data).try_long();
/*yog-source:1558:1564*/ let v_vFloat = (v_data).try_float();
/*yog-source:1596:1603*/ let v_vDouble = (v_data).try_double();
/*yog-source:1632:1638*/ return ((((((v_vByte).is_none() && (v_vShort).is_none()) && (v_vInt).is_some()) && (v_vLong).is_none()) && (v_vFloat).is_none()) && (v_vDouble).is_none());
}
pub fn ys_ReadLong(mut v_value: i64) -> i64 {
/*yog-source:1804:1808*/ let v_data = ::yog_api::DataValue::Long(v_value);
/*yog-source:1840:1846*/ return (match (v_data).try_long() { Some(value) => value, None => ((0i32) as i64) });
}
pub fn ys_KindLong(mut v_value: i64) -> bool {
/*yog-source:1936:1940*/ let v_data = ::yog_api::DataValue::Long(v_value);
/*yog-source:1976:1981*/ let v_vByte = (v_data).try_byte();
/*yog-source:2012:2018*/ let v_vShort = (v_data).try_short();
/*yog-source:2050:2054*/ let v_vInt = (v_data).try_int();
/*yog-source:2084:2089*/ let v_vLong = (v_data).try_long();
/*yog-source:2120:2126*/ let v_vFloat = (v_data).try_float();
/*yog-source:2158:2165*/ let v_vDouble = (v_data).try_double();
/*yog-source:2194:2200*/ return ((((((v_vByte).is_none() && (v_vShort).is_none()) && (v_vInt).is_none()) && (v_vLong).is_some()) && (v_vFloat).is_none()) && (v_vDouble).is_none());
}
pub fn ys_ReadFloat(mut v_value: f32) -> f32 {
/*yog-source:2367:2371*/ let v_data = ::yog_api::DataValue::Float(v_value);
/*yog-source:2403:2409*/ return (match (v_data).try_float() { Some(value) => value, None => ((0i32) as f32) });
}
pub fn ys_KindFloat(mut v_value: f32) -> bool {
/*yog-source:2501:2505*/ let v_data = ::yog_api::DataValue::Float(v_value);
/*yog-source:2541:2546*/ let v_vByte = (v_data).try_byte();
/*yog-source:2577:2583*/ let v_vShort = (v_data).try_short();
/*yog-source:2615:2619*/ let v_vInt = (v_data).try_int();
/*yog-source:2649:2654*/ let v_vLong = (v_data).try_long();
/*yog-source:2685:2691*/ let v_vFloat = (v_data).try_float();
/*yog-source:2723:2730*/ let v_vDouble = (v_data).try_double();
/*yog-source:2759:2765*/ return ((((((v_vByte).is_none() && (v_vShort).is_none()) && (v_vInt).is_none()) && (v_vLong).is_none()) && (v_vFloat).is_some()) && (v_vDouble).is_none());
}
pub fn ys_ReadDouble(mut v_value: f64) -> f64 {
/*yog-source:2933:2937*/ let v_data = ::yog_api::DataValue::Double(v_value);
/*yog-source:2969:2975*/ return (match (v_data).try_double() { Some(value) => value, None => ((0i32) as f64) });
}
pub fn ys_KindDouble(mut v_value: f64) -> bool {
/*yog-source:3069:3073*/ let v_data = ::yog_api::DataValue::Double(v_value);
/*yog-source:3109:3114*/ let v_vByte = (v_data).try_byte();
/*yog-source:3145:3151*/ let v_vShort = (v_data).try_short();
/*yog-source:3183:3187*/ let v_vInt = (v_data).try_int();
/*yog-source:3217:3222*/ let v_vLong = (v_data).try_long();
/*yog-source:3253:3259*/ let v_vFloat = (v_data).try_float();
/*yog-source:3291:3298*/ let v_vDouble = (v_data).try_double();
/*yog-source:3327:3333*/ return ((((((v_vByte).is_none() && (v_vShort).is_none()) && (v_vInt).is_none()) && (v_vLong).is_none()) && (v_vFloat).is_none()) && (v_vDouble).is_some());
}
}
