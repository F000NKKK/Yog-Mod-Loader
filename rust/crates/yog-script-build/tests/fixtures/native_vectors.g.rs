#[allow(non_snake_case)]
pub struct YsVectorProbe {
}
#[allow(non_snake_case, non_upper_case_globals, unused_mut, unused_parens, unused_labels)]
impl YsVectorProbe {
pub fn new() -> Self { Self {  } }
pub fn ys_Plane(mut v_ax: f32, mut v_ay: f32, mut v_bx: f32, mut v_by: f32, mut v_divisor: f32) -> f32 {
/*yog-source:145:146*/ let v_a = ::yog_api::graphics::Vec2::new(v_ax, v_ay);
/*yog-source:182:183*/ let v_b = ::yog_api::graphics::Vec2::new(v_bx, v_by);
/*yog-source:219:220*/ let v_c = ((v_a - v_b) / v_divisor);
/*yog-source:250:256*/ return ((v_c).dot((-v_a)) + (v_c).length_squared());
}
pub fn ys_Dot(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:391:392*/ let v_a = ::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az);
/*yog-source:432:433*/ let v_b = ::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz);
/*yog-source:469:475*/ return (v_a).dot(v_b);
}
pub fn ys_CrossX(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:592:597*/ let v_cross = (::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az)).cross(::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz));
/*yog-source:669:675*/ return (v_cross).x;
}
pub fn ys_CrossY(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:779:840*/ return ((::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az)).cross(::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz))).y;
}
pub fn ys_CrossZ(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:930:991*/ return ((::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az)).cross(::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz))).z;
}
pub fn ys_Length(mut v_x: f32, mut v_y: f32, mut v_z: f32) -> f32 {
/*yog-source:1046:1073*/ return (::yog_api::graphics::Vec3::new(v_x, v_y, v_z)).length();
}
pub fn ys_LengthSquared(mut v_x: f32, mut v_y: f32, mut v_z: f32) -> f32 {
/*yog-source:1135:1169*/ return (::yog_api::graphics::Vec3::new(v_x, v_y, v_z)).length_squared();
}
pub fn ys_Divide(mut v_x: f32, mut v_y: f32, mut v_z: f32, mut v_divisor: f32) -> f32 {
/*yog-source:1237:1269*/ return ((::yog_api::graphics::Vec3::new(v_x, v_y, v_z) / v_divisor)).y;
}
pub fn ys_Scale(mut v_x: f32, mut v_y: f32, mut v_z: f32, mut v_factor: f32) -> f32 {
/*yog-source:1335:1366*/ return ((::yog_api::graphics::Vec3::new(v_x, v_y, v_z) * v_factor)).x;
}
pub fn ys_Negate(mut v_x: f32, mut v_y: f32, mut v_z: f32) -> f32 {
/*yog-source:1421:1444*/ return ((-::yog_api::graphics::Vec3::new(v_x, v_y, v_z))).z;
}
pub fn ys_Add(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:1526:1575*/ return ((::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az) + ::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz))).x;
}
pub fn ys_Difference(mut v_ax: f32, mut v_ay: f32, mut v_az: f32, mut v_bx: f32, mut v_by: f32, mut v_bz: f32) -> f32 {
/*yog-source:1672:1673*/ let v_a = ::yog_api::graphics::Vec3::new(v_ax, v_ay, v_az);
/*yog-source:1713:1714*/ let v_b = ::yog_api::graphics::Vec3::new(v_bx, v_by, v_bz);
/*yog-source:1754:1755*/ let v_c = (v_a - v_b);
/*yog-source:1773:1779*/ return (v_c).z;
}
}
