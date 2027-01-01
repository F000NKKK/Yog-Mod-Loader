#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]
pub fn ys_Paint(v_target: &dyn ::yog_api::gfx_draw2d::Canvas2D, mut v_origin: ::yog_api::graphics::Vec2, mut v_text: &str) -> () {
/*yog-source:151:156*/ let v_width = ::yog_api::gfx_draw2d::Canvas2D::measure(v_target, v_text);
/*yog-source:189:259*/ ::yog_api::gfx_draw2d::Canvas2D::fill(v_target, v_origin, (v_origin + ::yog_api::graphics::Vec2::new(v_width, ((9.0f64) as f32))), 4278256131u32);
/*yog-source:269:316*/ ::yog_api::gfx_draw2d::Canvas2D::text(v_target, v_text, v_origin, ((1.0f64) as f32), 4294967295u32);
}

