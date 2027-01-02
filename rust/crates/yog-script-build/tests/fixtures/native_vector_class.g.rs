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
pub fn ys_Point(&self) -> ::yog_api::graphics::Vec2 {
/*yog-source:229:238*/ return self.f__position;
}
pub fn ys_Triple(&self) -> ::yog_api::graphics::Vec3 {
/*yog-source:269:319*/ return ::yog_api::graphics::Vec3::new((self.f__position).x, (self.f__position).y, (self.f__position).x);
}
pub fn ys_Replace(&mut self, mut v_position: ::yog_api::graphics::Vec2) -> () {
/*yog-source:365:379*/ self.f__position = v_position;
}
pub fn ys_TryPosition(&self, mut v_present: bool) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:463:470*/ if v_present {
/*yog-source:474:480*/ return Some(self.f__position);
}
/*yog-source:502:508*/ return None;
}
pub fn ys_Distance2(&self, mut v_target: ::yog_api::graphics::Vec2) -> f32 {
/*yog-source:574:610*/ return ((v_target - self.f__position)).length_squared();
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
/*yog-source:157:163*/ return v_p.ys_Distance2((v_p.ys_Point() * f32::from_bits(0x40000000u32)));
}
pub fn ys_Replace(mut v_x: f32, mut v_y: f32) -> f32 {
/*yog-source:263:264*/ let mut v_p = YsPointer::new(::yog_api::graphics::Vec2::new(v_x, v_y));
/*yog-source:315:323*/ let mut v_position = v_p.ys_Position();
/*yog-source:352:360*/ let v_original = v_position;
/*yog-source:381:389*/ v_position = ::yog_api::graphics::Vec2::new(v_y, v_x);
/*yog-source:419:438*/ v_p.ys_Replace(v_position);
/*yog-source:448:456*/ v_position = ::yog_api::graphics::Vec2::new(f32::from_bits(0x00000000u32), f32::from_bits(0x00000000u32));
/*yog-source:496:502*/ return (((v_p.ys_Triple()).y + (v_original).x) + (v_position).x);
}
pub fn ys_First(mut v_left: Option<::yog_api::graphics::Vec2>, mut v_right: Option<::yog_api::graphics::Vec2>) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:614:627*/ return (match v_left { Some(value) => Some(value), None => v_right });
}
pub fn ys_Choose(mut v_first: bool, mut v_left: Option<::yog_api::graphics::Vec2>, mut v_right: Option<::yog_api::graphics::Vec2>) -> Option<::yog_api::graphics::Vec2> {
/*yog-source:709:729*/ return (if v_first { v_left } else { v_right });
}
pub fn ys_FloatFirst(mut v_left: Option<f32>, mut v_right: Option<f32>) -> Option<f32> {
/*yog-source:791:804*/ return (match v_left { Some(value) => Some(value), None => v_right });
}
pub fn ys_FloatChoose(mut v_first: bool, mut v_left: Option<f32>, mut v_right: Option<f32>) -> Option<f32> {
/*yog-source:879:899*/ return (if v_first { v_left } else { v_right });
}
pub fn ys_Resolve(mut v_value: Option<::yog_api::graphics::Vec2>, mut v_fallback: ::yog_api::graphics::Vec2) -> ::yog_api::graphics::Vec2 {
/*yog-source:972:989*/ return (match v_value { Some(value) => value, None => v_fallback });
}
pub fn ys_Narrow(mut v_value: Option<::yog_api::graphics::Vec2>) -> f32 {
/*yog-source:1050:1063*/ if (v_value).is_none() {
/*yog-source:1067:1073*/ return f32::from_bits(0x00000000u32);
}
/*yog-source:1092:1098*/ return ((v_value).expect("checked non-null scalar")).x;
}
pub fn ys_Optional(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1187:1188*/ let v_p = YsPointer::new(::yog_api::graphics::Vec2::new(v_x, v_y));
/*yog-source:1235:1240*/ let v_point = v_p.ys_TryPosition(v_present);
/*yog-source:1289:1294*/ let v_value = Self::ys_Resolve(v_point, ::yog_api::graphics::Vec2::new(v_y, v_x));
/*yog-source:1340:1346*/ return ((v_value).x + Self::ys_Narrow(v_point));
}
pub fn ys_Lift(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1447:1454*/ if v_present {
/*yog-source:1458:1464*/ return Self::ys_Narrow(Some(::yog_api::graphics::Vec2::new(v_x, v_y)));
}
/*yog-source:1502:1508*/ return Self::ys_Narrow(None);
}
pub fn ys_Full3(mut v_value: Option<::yog_api::graphics::Vec3>) -> f32 {
/*yog-source:1603:1616*/ if (v_value).is_none() {
/*yog-source:1620:1626*/ return f32::from_bits(0x00000000u32);
}
/*yog-source:1645:1651*/ return ((v_value).expect("checked non-null scalar")).z;
}
pub fn ys_Lift3(mut v_x: f32, mut v_y: f32, mut v_present: bool) -> f32 {
/*yog-source:1737:1744*/ if v_present {
/*yog-source:1748:1754*/ return Self::ys_Full3(Some(::yog_api::graphics::Vec3::new(v_x, v_y, v_x)));
}
/*yog-source:1794:1800*/ return Self::ys_Full3(None);
}
}
