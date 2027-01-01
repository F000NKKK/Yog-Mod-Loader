#[allow(non_snake_case)]
pub struct YsPointer {
f__position: ::yog_api::graphics::Vec2,
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsPointer {
pub fn new(mut v_position: ::yog_api::graphics::Vec2) -> Self { Self { f__position: v_position } }
pub fn ys_Position(&self) -> ::yog_api::graphics::Vec2 {
/*yog-source:190:199*/ return self.f__position;
}
pub fn ys_Replace(&mut self, mut v_position: ::yog_api::graphics::Vec2) -> () {
/*yog-source:245:259*/ self.f__position = v_position;
}
pub fn ys_TryPosition(&self, mut v_present: bool) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:343:350*/ if v_present {
/*yog-source:354:360*/ return Some(self.f__position);
}
/*yog-source:382:388*/ return None;
}
pub fn ys_Distance2(&self, mut v_target: ::yog_api::graphics::Vec2) -> f32 {
/*yog-source:454:490*/ return ((v_target - self.f__position)).length_squared();
}
}

#[allow(non_snake_case)]
pub struct YsPointerProbe {
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsPointerProbe {
pub fn new() -> Self { Self {  } }
pub fn ys_Run(mut v_x: f32, mut v_y: f32) -> f32 {
/*yog-source:113:114*/ let v_p = YsPointer::new(::yog_api::graphics::Vec2::new(v_x, v_y));
/*yog-source:157:163*/ return v_p.ys_Distance2((v_p.ys_Position() * f32::from_bits(0x40000000u32)));
}
pub fn ys_Replace(mut v_x: f32, mut v_y: f32) -> f32 {
/*yog-source:268:269*/ let mut v_p = YsPointer::new(::yog_api::graphics::Vec2::new(v_x, v_y));
/*yog-source:320:328*/ let mut v_position = v_p.ys_Position();
/*yog-source:357:365*/ let v_original = v_position;
/*yog-source:386:394*/ v_position = ::yog_api::graphics::Vec2::new(v_y, v_x);
/*yog-source:424:443*/ v_p.ys_Replace(v_position);
/*yog-source:453:461*/ v_position = ::yog_api::graphics::Vec2::new(f32::from_bits(0x00000000u32), f32::from_bits(0x00000000u32));
/*yog-source:501:507*/ return (((v_p.ys_Position()).y + (v_original).x) + (v_position).x);
}
pub fn ys_First(mut v_left: Option<::yog_api::graphics::Vec2>, mut v_right: Option<::yog_api::graphics::Vec2>) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:623:636*/ return (match v_left { Some(value) => Some(value), None => v_right });
}
pub fn ys_Choose(mut v_first: bool, mut v_left: Option<::yog_api::graphics::Vec2>, mut v_right: Option<::yog_api::graphics::Vec2>) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:718:738*/ return (if v_first { v_left } else { v_right });
}
pub fn ys_FloatFirst(mut v_left: Option<f32>, mut v_right: Option<f32>) -> Option<f32> {
/*yog-source:800:813*/ return (match v_left { Some(value) => Some(value), None => v_right });
}
pub fn ys_FloatChoose(mut v_first: bool, mut v_left: Option<f32>, mut v_right: Option<f32>) -> Option<f32> {
/*yog-source:888:908*/ return (if v_first { v_left } else { v_right });
}
pub fn ys_Resolve(mut v_value: Option<::yog_api::graphics::Vec2>, mut v_fallback: ::yog_api::graphics::Vec2) -> ::yog_api::graphics::Vec2 {
/*yog-source:981:998*/ return (match v_value { Some(value) => value, None => v_fallback });
}
pub fn ys_Narrow(mut v_value: Option<::yog_api::graphics::Vec2>) -> f32 {
/*yog-source:1059:1072*/ if (v_value).is_none() {
/*yog-source:1076:1082*/ return f32::from_bits(0x00000000u32);
}
/*yog-source:1101:1107*/ return ((v_value).expect("checked non-null scalar")).x;
}
pub fn ys_Optional(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1196:1197*/ let v_p = YsPointer::new(::yog_api::graphics::Vec2::new(v_x, v_y));
/*yog-source:1244:1249*/ let v_point = v_p.ys_TryPosition(v_present);
/*yog-source:1298:1303*/ let v_value = Self::ys_Resolve(v_point, ::yog_api::graphics::Vec2::new(v_y, v_x));
/*yog-source:1349:1355*/ return ((v_value).x + Self::ys_Narrow(v_point));
}
pub fn ys_Lift(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1456:1463*/ if v_present {
/*yog-source:1467:1473*/ return Self::ys_Narrow(Some(::yog_api::graphics::Vec2::new(v_x, v_y)));
}
/*yog-source:1511:1517*/ return Self::ys_Narrow(None);
}
pub fn ys_Full3(mut v_value: Option<::yog_api::graphics::Vec3>) -> f32 {
/*yog-source:1612:1625*/ if (v_value).is_none() {
/*yog-source:1629:1635*/ return f32::from_bits(0x00000000u32);
}
/*yog-source:1654:1660*/ return ((v_value).expect("checked non-null scalar")).z;
}
pub fn ys_Lift3(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1746:1753*/ if v_present {
/*yog-source:1757:1763*/ return Self::ys_Full3(Some(::yog_api::graphics::Vec3::new(v_x, v_y, v_x)));
}
/*yog-source:1803:1809*/ return Self::ys_Full3(None);
}
}
