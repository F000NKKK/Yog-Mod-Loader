#[derive(Clone, Copy)]
#[allow(non_snake_case)]
pub struct YsView {
f_Origin: ::yog_api::graphics::Vec2,
f_Zoom: f32,
}
#[allow(non_snake_case, non_upper_case_globals, unused_parens, unused_variables, unused_labels)]
impl YsView {
pub fn new(v_origin: ::yog_api::graphics::Vec2, v_zoom: f32) -> Self { Self {
f_Origin: v_origin,
f_Zoom: v_zoom,
} }
#[inline]
pub fn ys_Origin(&self) -> ::yog_api::graphics::Vec2 { self.f_Origin }
#[inline]
pub fn ys_Zoom(&self) -> f32 { self.f_Zoom }
pub fn ys_Local(&self, v_point: ::yog_api::graphics::Vec2) -> ::yog_api::graphics::Vec2 { /*yog-source:216:223*/ let v_shifted = (v_point - self.f_Origin);
/*yog-source:259:265*/ return (v_shifted / self.f_Zoom);
 }
pub fn ys_Identity(v_value: ::yog_api::graphics::Vec3) -> ::yog_api::graphics::Vec3 { /*yog-source:341:346*/ return v_value;
 }
}

#[allow(non_snake_case)]
pub struct YsViewProbe {
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsViewProbe {
pub fn new() -> Self { Self {  } }
pub fn ys_Run(mut v_x: f32, mut v_y: f32, mut v_scale: f32) -> f32 {
/*yog-source:121:122*/ let v_v = YsView::new(::yog_api::graphics::Vec2::new(v_x, v_y), v_scale);
/*yog-source:169:175*/ return ((v_v.ys_Local(::yog_api::graphics::Vec2::new(v_y, v_x))).x + ((v_v).f_Origin).y);
}
}
