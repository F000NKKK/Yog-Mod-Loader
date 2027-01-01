#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]
pub fn ys_Visit(mut v_min: ::yog_api::graphics::Vec2, mut v_max: ::yog_api::graphics::Vec2, mut v_draw: impl FnMut(::yog_api::graphics::Vec2, ::yog_api::graphics::Vec2) -> ()) -> () {
__yog_callback_Visit(v_min, v_max, &mut v_draw)
}
#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]
fn __yog_callback_Visit<YogCallback2: FnMut(::yog_api::graphics::Vec2, ::yog_api::graphics::Vec2) -> ()>(mut v_min: ::yog_api::graphics::Vec2, mut v_max: ::yog_api::graphics::Vec2, v_draw: &mut YogCallback2) -> () {
/*yog-source:154:168*/ v_draw(v_min, v_max);
}
#[allow(non_snake_case, unused_mut, unused_parens, unused_labels)]
pub fn ys_Paint(v_target: &dyn ::yog_api::gfx_draw2d::Canvas2D, mut v_origin: ::yog_api::graphics::Vec2, mut v_text: &str) -> () {
/*yog-source:269:274*/ let v_width = ::yog_api::gfx_draw2d::Canvas2D::measure(v_target, v_text);
/*yog-source:307:420*/ ys_Visit(v_origin, (v_origin + ::yog_api::graphics::Vec2::new(v_width, ((9.0f64) as f32))), |v_min: ::yog_api::graphics::Vec2, v_max: ::yog_api::graphics::Vec2| { ::yog_api::gfx_draw2d::Canvas2D::fill(v_target, v_min, v_max, 4278256131u32); });
/*yog-source:430:477*/ ::yog_api::gfx_draw2d::Canvas2D::text(v_target, v_text, v_origin, ((1.0f64) as f32), 4294967295u32);
}

