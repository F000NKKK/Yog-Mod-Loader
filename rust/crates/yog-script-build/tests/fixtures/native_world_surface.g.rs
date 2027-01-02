#[derive(Clone, Copy)]
#[allow(non_snake_case)]
pub struct YsSurface {
f_Origin: ::yog_api::graphics::Vec3,
f_Right: ::yog_api::graphics::Vec3,
f_Up: ::yog_api::graphics::Vec3,
}
#[allow(non_snake_case, non_upper_case_globals, unused_parens, unused_variables, unused_labels)]
impl YsSurface {
pub fn new(v_origin: ::yog_api::graphics::Vec3, v_right: ::yog_api::graphics::Vec3, v_up: ::yog_api::graphics::Vec3) -> Self { Self {
f_Origin: v_origin,
f_Right: v_right,
f_Up: v_up,
} }
#[inline]
pub fn ys_Origin(&self) -> ::yog_api::graphics::Vec3 { self.f_Origin }
#[inline]
pub fn ys_Right(&self) -> ::yog_api::graphics::Vec3 { self.f_Right }
#[inline]
pub fn ys_Up(&self) -> ::yog_api::graphics::Vec3 { self.f_Up }
pub fn ys_Draw(&self, v_target: &dyn ::yog_api::gfx_gl::WorldSurface) -> () { /*yog-source:309:339*/ ::yog_api::gfx_gl::WorldSurface::draw(v_target, self.f_Origin, self.f_Right, self.f_Up);
 }
}

