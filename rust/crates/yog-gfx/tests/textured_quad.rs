use yog_gfx::core::*;
use yog_gfx::graphics::Vec3;

#[test]
fn textured_quad_uses_original_winding_uv_and_interleaved_layout() {
    let vertices = textured_quad_bytes(
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(-1.0, 1.0, 2.0),
    );
    let expected = [
        [2.0f32, 1.0, 1.0, 0.0, 1.0],
        [6.0, 1.0, 1.0, 1.0, 1.0],
        [6.0, 6.0, 1.0, 1.0, 0.0],
        [2.0, 1.0, 1.0, 0.0, 1.0],
        [6.0, 6.0, 1.0, 1.0, 0.0],
        [2.0, 6.0, 1.0, 0.0, 0.0],
    ];
    assert_eq!(TEXTURED_VERTEX_STRIDE, 20);
    assert_eq!(TEXTURED_VERTEX_UV_OFFSET, 12);
    assert_eq!(TEXTURED_QUAD_VERTICES, 6);
    assert_eq!(vertices.len(), 120);
    assert_eq!(
        vertices.as_slice(),
        expected
            .into_iter()
            .flatten()
            .flat_map(f32::to_ne_bytes)
            .collect::<Vec<_>>()
    );
}

#[test]
fn quad_bytes_match_scalar_reference_for_arbitrary_axes_and_camera() {
    let mut seed = 0x9E37_79B9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as i32 as f32) / 8192.0
    };
    for _ in 0..8192 {
        let [o, r, u, c] = std::array::from_fn(|_| std::array::from_fn(|_| next()));
        let actual = textured_quad_bytes(
            Vec3::from_array(o),
            Vec3::from_array(r),
            Vec3::from_array(u),
            Vec3::from_array(c),
        );
        let mut reference = Vec::new();
        for (a, b) in [
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 1.0),
            (0.0, 0.0),
            (1.0, 1.0),
            (0.0, 1.0),
        ] {
            let p = [0, 1, 2].map(|i| o[i] + r[i] * a + u[i] * b - c[i]);
            for value in [p[0], p[1], p[2], a, 1.0 - b] {
                reference.extend_from_slice(&value.to_ne_bytes());
            }
        }
        assert_eq!(actual.as_slice(), reference);
    }
}
