#[allow(non_snake_case)]
pub struct YsGraph {
f__points: Vec<::yog_api::graphics::Vec2>,
f__history: Vec<::yog_api::graphics::Vec3>,
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsGraph {
pub fn new() -> Self { Self { f__points: vec![::yog_api::graphics::Vec2::default(); usize::try_from(256i32).expect("negative Yog array length")], f__history: Vec::<::yog_api::graphics::Vec3>::new() } }
pub fn ys_Set(&mut self, mut v_index: i32, mut v_value: ::yog_api::graphics::Vec2) -> () {
/*yog-source:242:256*/ self.f__points[(v_index) as usize] = v_value;
}
pub fn ys_Read(&self, mut v_index: i32) -> ::yog_api::graphics::Vec2 {
/*yog-source:315:329*/ return self.f__points[(v_index) as usize];
}
pub fn ys_Add(&mut self, mut v_value: ::yog_api::graphics::Vec3) -> () {
/*yog-source:368:387*/ (self.f__history).push(v_value);
}
pub fn ys_ReadHistory(&self, mut v_index: i32) -> ::yog_api::graphics::Vec3 {
/*yog-source:445:460*/ return self.f__history[(v_index) as usize];
}
pub fn ys_ReplaceHistory(&mut self, mut v_index: i32, mut v_value: ::yog_api::graphics::Vec3) -> () {
/*yog-source:521:536*/ self.f__history[(v_index) as usize] = v_value;
}
}
