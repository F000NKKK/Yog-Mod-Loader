use std::cell::RefCell;
use yog_abi::{YogGfxApi, YogStr};

use super::*;

#[derive(Debug, PartialEq)]
enum Call {
    Shader(String, String),
    Vao,
    Buffer,
    Upload(u32, Vec<u8>, bool),
    Attribute(u32, u32, u32, u8, u8, bool, u32, u32),
    Matrix(u32, String, [f32; 16]),
    Sampler(u32, String, i32),
    Update(u32, u32, Vec<u8>),
    Bind(u32, u32),
    Draw(u32, u32, u8, u32, u32),
    DeleteVao(u32),
    DeleteBuffer(u32),
    DeleteShader(u32),
    DeleteTexture(u32),
}

#[derive(Default)]
struct Fixture {
    failure: Option<WorldQuadInitError>,
    calls: Vec<Call>,
}

thread_local! {
    static TRACE: RefCell<Fixture> = RefCell::new(Fixture::default());
}

fn record(call: Call) {
    TRACE.with_borrow_mut(|f| f.calls.push(call));
}

fn failed(at: WorldQuadInitError) -> bool {
    TRACE.with_borrow(|f| f.failure == Some(at))
}

fn take_trace() -> Vec<Call> {
    TRACE.with_borrow_mut(|f| std::mem::take(&mut f.calls))
}

unsafe extern "C" fn shader(vert: YogStr, frag: YogStr, out: *mut u32) -> bool {
    // SAFETY: the SDK supplies valid shader slices for this call and an out pointer.
    record(Call::Shader(
        unsafe { vert.as_str() }.into(),
        unsafe { frag.as_str() }.into(),
    ));
    if failed(WorldQuadInitError::Shader) {
        return false;
    }
    unsafe { *out = 11 };
    true
}

unsafe extern "C" fn vao() -> u32 {
    record(Call::Vao);
    if failed(WorldQuadInitError::VertexArray) {
        0
    } else {
        22
    }
}

unsafe extern "C" fn buffer() -> u32 {
    record(Call::Buffer);
    if failed(WorldQuadInitError::Buffer) {
        0
    } else {
        33
    }
}

unsafe extern "C" fn upload(handle: u32, bytes: *const u8, len: u32, dynamic: bool) {
    // SAFETY: SDK passes an initialized slice valid until this callback returns.
    record(Call::Upload(
        handle,
        unsafe { std::slice::from_raw_parts(bytes, len as usize) }.to_vec(),
        dynamic,
    ));
}

unsafe extern "C" fn attribute(
    vao: u32,
    vbo: u32,
    index: u32,
    components: u8,
    dtype: u8,
    normalized: bool,
    stride: u32,
    offset: u32,
) {
    record(Call::Attribute(
        vao, vbo, index, components, dtype, normalized, stride, offset,
    ));
}

unsafe extern "C" fn matrix(handle: u32, name: YogStr, values: *const f32) {
    // SAFETY: the SDK passes a valid borrowed name and 16 matrix floats.
    record(Call::Matrix(
        handle,
        unsafe { name.as_str() }.into(),
        unsafe { *values.cast::<[f32; 16]>() },
    ));
}

unsafe extern "C" fn sampler(handle: u32, name: YogStr, value: i32) {
    // SAFETY: SDK passes a borrowed name for the duration of this call.
    record(Call::Sampler(
        handle,
        unsafe { name.as_str() }.into(),
        value,
    ));
}

unsafe extern "C" fn update(handle: u32, offset: u32, bytes: *const u8, len: u32) {
    // SAFETY: the SDK passes an initialized slice valid during this call.
    record(Call::Update(
        handle,
        offset,
        unsafe { std::slice::from_raw_parts(bytes, len as usize) }.to_vec(),
    ));
}

unsafe extern "C" fn bind(unit: u32, handle: u32) {
    record(Call::Bind(unit, handle));
}

unsafe extern "C" fn draw(vao: u32, shader: u32, mode: u8, first: u32, count: u32) {
    record(Call::Draw(vao, shader, mode, first, count));
}

unsafe extern "C" fn delete_vao(handle: u32) {
    record(Call::DeleteVao(handle));
}
unsafe extern "C" fn delete_buffer(handle: u32) {
    record(Call::DeleteBuffer(handle));
}
unsafe extern "C" fn delete_shader(handle: u32) {
    record(Call::DeleteShader(handle));
}
unsafe extern "C" fn delete_texture(handle: u32) {
    record(Call::DeleteTexture(handle));
}

fn fixture(failure: Option<WorldQuadInitError>) -> YogGfxApi {
    TRACE.with_borrow_mut(|f| {
        *f = Fixture {
            failure,
            calls: Vec::new(),
        }
    });
    let mut table = crate::testing::null_api(800.0, 600.0);
    table.view_proj = std::array::from_fn(|i| i as f32 + 0.125);
    table.prog_create = shader;
    table.vao_create = vao;
    table.buf_create = buffer;
    table.buf_data = upload;
    table.vao_attrib = attribute;
    table.prog_uniform_mat4 = matrix;
    table.prog_uniform_1i = sampler;
    table.buf_subdata = update;
    table.tex_bind = bind;
    table.draw_arrays = draw;
    table.vao_delete = delete_vao;
    table.buf_delete = delete_buffer;
    table.prog_delete = delete_shader;
    table.tex_delete = delete_texture;
    table
}

#[test]
fn pipeline_reused_across_frames_with_exact_draw_arguments() {
    let table = fixture(None);
    // SAFETY: table stays alive throughout the render calls below.
    let ctx = unsafe { GfxContext::from_raw(&table) };
    let renderer = WorldQuadRenderer::create(&ctx).unwrap();
    let mut expected = vec![
        Call::Shader(VERTEX_SHADER.into(), FRAGMENT_SHADER.into()),
        Call::Vao,
        Call::Buffer,
        Call::Upload(33, vec![0; 120], true),
        Call::Attribute(22, 33, 0, 3, 0, false, 20, 0),
        Call::Attribute(22, 33, 1, 2, 0, false, 20, 12),
    ];
    for frame in 0..2 {
        let mut next = table;
        next.view_proj = std::array::from_fn(|i| (frame * 16 + i) as f32);
        // SAFETY: this separate frame table stays alive during its draws.
        let ctx = unsafe { GfxContext::from_raw(&next) };
        renderer.begin(&ctx);
        expected.extend([
            Call::Matrix(11, "view_proj".into(), next.view_proj),
            Call::Sampler(11, "screen".into(), 0),
        ]);
        for index in 0..3 {
            let vertices = std::array::from_fn(|i| (i + index + frame * 3) as u8);
            let texture = Texture {
                handle: 100 + index as u32,
            };
            renderer.draw(&ctx, &texture, &vertices);
            expected.extend([
                Call::Update(33, 0, vertices.to_vec()),
                Call::Bind(0, texture.handle),
                Call::Draw(22, 11, 0, 0, 6),
            ]);
        }
    }
    renderer.release(&ctx);
    expected.extend([
        Call::DeleteVao(22),
        Call::DeleteBuffer(33),
        Call::DeleteShader(11),
    ]);
    assert_eq!(take_trace(), expected);
}

#[test]
fn failed_creation_rolls_back_only_live_handles() {
    use WorldQuadInitError::*;
    for (failure, suffix) in [
        (Shader, vec![]),
        (VertexArray, vec![Call::Vao, Call::DeleteShader(11)]),
        (
            Buffer,
            vec![
                Call::Vao,
                Call::Buffer,
                Call::DeleteVao(22),
                Call::DeleteShader(11),
            ],
        ),
    ] {
        let table = fixture(Some(failure));
        // SAFETY: table stays alive throughout initialization.
        let ctx = unsafe { GfxContext::from_raw(&table) };
        assert_eq!(WorldQuadRenderer::create(&ctx).err(), Some(failure));
        let mut expected = vec![Call::Shader(VERTEX_SHADER.into(), FRAGMENT_SHADER.into())];
        expected.extend(suffix);
        assert_eq!(take_trace(), expected);
    }
}

#[test]
fn bound_world_surface_draws_with_current_camera_and_texture() {
    let table = fixture(None);
    let ctx = unsafe { GfxContext::from_raw(&table) };
    let renderer = WorldQuadRenderer::create(&ctx).unwrap();
    take_trace();
    for frame in 0..3 {
        let mut next = table;
        next.camera_pos = [frame as f32 * 4.0, -0.5, 1.25];
        let ctx = unsafe { GfxContext::from_raw(&next) };
        let texture = Texture {
            handle: 100 + frame,
        };
        let target = renderer.surface(&ctx, &texture);
        let origin = Vec3::new(1.0, 2.0, 3.0);
        let right = Vec3::new(4.0, 0.0, 0.0);
        let up = Vec3::new(0.0, 5.0, 0.0);
        let target: &dyn WorldSurface = &target;
        target.draw(origin, right, up);
        assert_eq!(
            take_trace(),
            [
                Call::Update(
                    33,
                    0,
                    crate::core::textured_quad_bytes(
                        origin,
                        right,
                        up,
                        Vec3::from_array(next.camera_pos)
                    )
                    .to_vec()
                ),
                Call::Bind(0, texture.handle),
                Call::Draw(22, 11, 0, 0, 6),
            ]
        );
    }
    renderer.release(&ctx);
    assert_eq!(
        take_trace(),
        [
            Call::DeleteVao(22),
            Call::DeleteBuffer(33),
            Call::DeleteShader(11)
        ]
    );
}
