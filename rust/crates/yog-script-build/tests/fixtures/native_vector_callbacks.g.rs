#[derive(Clone, Copy)]
#[allow(non_snake_case)]
pub struct YsViewport {
f_Origin: ::yog_api::graphics::Vec2,
}
#[allow(non_snake_case, non_upper_case_globals, unused_parens, unused_variables, unused_labels)]
impl YsViewport {
pub fn new(v_origin: ::yog_api::graphics::Vec2) -> Self { Self {
f_Origin: v_origin,
} }
#[inline]
pub fn ys_Origin(&self) -> ::yog_api::graphics::Vec2 { self.f_Origin }
pub fn ys_Visit(&self, v_offset: ::yog_api::graphics::Vec2, mut v_callback: impl FnMut(::yog_api::graphics::Vec2) -> ()) -> () { /*yog-source:184:209*/ v_callback((self.f_Origin + v_offset));
/*yog-source:219:235*/ v_callback(self.f_Origin);
 }
pub fn ys_Map(&self, mut v_callback: impl FnMut(::yog_api::graphics::Vec2) -> ::yog_api::graphics::Vec3) -> ::yog_api::graphics::Vec3 { /*yog-source:301:317*/ return v_callback(self.f_Origin);
 }
}
