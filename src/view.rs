use crate::{Profile, course::*, game::*};
use macroquad::{
    material::{Material, MaterialParams, gl_use_default_material, gl_use_material, load_material},
    models::{Mesh, Vertex, draw_mesh},
    prelude::*,
};
use std::collections::VecDeque;

const INK: Color = color_u8!(12, 27, 48, 255);
const ICE: Color = color_u8!(146, 182, 205, 255);
const MINT: Color = color_u8!(71, 244, 215, 255);
const SUN: Color = color_u8!(255, 188, 72, 255);
const SKY_TOP: Color = color_u8!(116, 201, 245, 255);
const SKY_HORIZON: Color = color_u8!(224, 245, 255, 255);
const SURVIVE_SKY_TOP: Color = color_u8!(58, 124, 228, 255);
const SURVIVE_SKY_HORIZON: Color = color_u8!(170, 214, 252, 255);
const DANGER: Color = color_u8!(255, 86, 72, 255);
const BEND_LOD_DIST2: f32 = 140. * 140.;

const FOG_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec4 color0;
varying lowp vec4 v_color;
varying lowp float v_fog;
uniform mat4 Model;
uniform mat4 Projection;
uniform vec3 u_offset;
uniform vec3 u_cam;
uniform vec2 u_fog;
void main() {
    vec3 world_pos = position + u_offset;
    gl_Position = Projection * Model * vec4(world_pos, 1.0);
    v_color = color0 / 255.0;
    float d = length(world_pos - u_cam);
    float t = clamp((d - u_fog.x) / max(u_fog.y - u_fog.x, 1.0), 0.0, 1.0);
    v_fog = t * t * (3.0 - 2.0 * t);
}
"#;

const FOG_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec4 v_color;
varying lowp float v_fog;
uniform vec3 u_fog_color;
void main() {
    gl_FragColor = vec4(mix(v_color.rgb, u_fog_color, v_fog), v_color.a);
}
"#;

const TEX_FOG_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec4 v_color;
varying highp vec2 v_uv;
varying lowp float v_fog;
uniform mat4 Model;
uniform mat4 Projection;
uniform vec3 u_offset;
uniform vec3 u_cam;
uniform vec2 u_fog;
void main() {
    vec3 world_pos = position + u_offset;
    gl_Position = Projection * Model * vec4(world_pos, 1.0);
    v_color = color0 / 255.0;
    v_uv = texcoord;
    float d = length(world_pos - u_cam);
    float t = clamp((d - u_fog.x) / max(u_fog.y - u_fog.x, 1.0), 0.0, 1.0);
    v_fog = t * t * (3.0 - 2.0 * t);
}
"#;

const TEX_FOG_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec4 v_color;
varying highp vec2 v_uv;
varying lowp float v_fog;
uniform sampler2D Texture;
uniform vec3 u_fog_color;
void main() {
    vec4 tex = texture2D(Texture, v_uv);
    vec3 col = tex.rgb * v_color.rgb;
    gl_FragColor = vec4(mix(col, u_fog_color, v_fog), tex.a * v_color.a);
}
"#;

// GPU-animated survival sky armada: rotates saw blades & drills around each
// drone's hub via texcoord=(dx,dz) and normal=(spin_speed, glow_mode, phase, bob).
const ARMADA_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;
varying lowp vec4 v_color;
varying lowp float v_fog;
varying lowp float v_glow;
uniform mat4 Model;
uniform mat4 Projection;
uniform vec3 u_offset;
uniform vec3 u_cam;
uniform vec2 u_fog;
uniform float u_time;
uniform float u_urgency;
void main() {
    vec3 p = position;
    float spin = normal.x;
    if (abs(spin) > 0.01) {
        float ang = u_time * spin + normal.z * 6.2831;
        float c = cos(ang);
        float s = sin(ang);
        p.x = p.x - texcoord.x + (texcoord.x * c - texcoord.y * s);
        p.z = p.z - texcoord.y + (texcoord.x * s + texcoord.y * c);
    }
    p.y += sin(u_time * 0.9 + normal.z * 6.2831) * normal.w;
    vec3 world_pos = p + u_offset;
    gl_Position = Projection * Model * vec4(world_pos, 1.0);
    vec3 col = color0.rgb / 255.0;
    float mode = normal.y;
    float glow = 0.0;
    if (mode > 0.5 && mode < 1.5) {
        float rate = 3.2 + u_urgency * 6.5;
        float pulse = 0.45 + 0.55 * sin(u_time * rate + normal.z * 11.3);
        col = mix(vec3(0.45, 0.05, 0.04), vec3(1.0, 0.24, 0.14), pulse);
        glow = pulse * (0.35 + u_urgency * 0.45);
    } else if (mode >= 1.5) {
        float rate = 1.8 + u_urgency * 3.5;
        float pulse = 0.65 + 0.35 * sin(u_time * rate + normal.z * 7.1);
        col = mix(vec3(0.75, 0.28, 0.04), vec3(1.0, 0.72, 0.16), pulse);
        glow = pulse * 0.22;
    }
    v_color = vec4(col, color0.a / 255.0);
    v_glow = glow;
    float d = length(world_pos - u_cam);
    float t = clamp((d - u_fog.x) / max(u_fog.y - u_fog.x, 1.0), 0.0, 1.0);
    v_fog = t * t * (3.0 - 2.0 * t);
}
"#;

const ARMADA_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec4 v_color;
varying lowp float v_fog;
varying lowp float v_glow;
uniform vec3 u_fog_color;
void main() {
    // Let beacons/hazard lights punch slightly further through atmospheric haze.
    float f = v_fog * (1.0 - v_glow * 0.55);
    gl_FragColor = vec4(mix(v_color.rgb, u_fog_color, f), v_color.a);
}
"#;

const BEAM_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec4 color0;
attribute vec4 normal;
varying lowp vec4 v_color;
varying lowp float v_fade;
uniform mat4 Model;
uniform mat4 Projection;
uniform vec3 u_offset;
uniform vec3 u_cam;
uniform vec2 u_fog;
uniform float u_time;
uniform float u_urgency;
void main() {
    vec3 p = position;
    p.y += sin(u_time * 0.9 + normal.z * 6.2831) * normal.w;
    vec3 world_pos = p + u_offset;
    gl_Position = Projection * Model * vec4(world_pos, 1.0);
    float shimmer = 0.88 + 0.12 * sin(u_time * 2.4 + normal.z * 9.7);
    v_color = vec4(color0.rgb / 255.0, (color0.a / 255.0) * shimmer * (1.0 + u_urgency * 0.35));
    float d = length(world_pos - u_cam);
    float t = clamp((d - u_fog.x) / max(u_fog.y - u_fog.x, 1.0), 0.0, 1.0);
    v_fade = 1.0 - t * t * (3.0 - 2.0 * t);
}
"#;

const BEAM_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec4 v_color;
varying lowp float v_fade;
void main() {
    gl_FragColor = vec4(v_color.rgb, v_color.a * v_fade);
}
"#;

#[inline]
fn push_quad(mesh: &mut Mesh, a: Vec3, e1: Vec3, e2: Vec3, color: Color) {
    let base = mesh.vertices.len() as u16;
    let c: [u8; 4] = color.into();
    let n = Vec4::ZERO;
    mesh.vertices.push(Vertex {
        position: a,
        uv: Vec2::ZERO,
        color: c,
        normal: n,
    });
    mesh.vertices.push(Vertex {
        position: a + e1,
        uv: Vec2::ZERO,
        color: c,
        normal: n,
    });
    mesh.vertices.push(Vertex {
        position: a + e1 + e2,
        uv: Vec2::ZERO,
        color: c,
        normal: n,
    });
    mesh.vertices.push(Vertex {
        position: a + e2,
        uv: Vec2::ZERO,
        color: c,
        normal: n,
    });
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn push_rbox(mesh: &mut Mesh, center: Vec3, across: Vec3, dir: Vec3, size: Vec3, color: Color) {
    let u = across * size.x;
    let v = Vec3::Y * size.y;
    let w = dir * size.z;
    let a = center - (u + v + w) * 0.5;
    push_quad(mesh, a, u, w, color);
    push_quad(mesh, a + v, u, w, color);
    push_quad(mesh, a, u, v, color);
    push_quad(mesh, a + w, u, v, color);
    push_quad(mesh, a, w, v, color);
    push_quad(mesh, a + u, w, v, color);
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DeckKey([u32; 8]);

fn deck_key(d: Deck, finish: bool) -> DeckKey {
    DeckKey([
        d.origin.x.to_bits(),
        d.origin.y.to_bits(),
        d.origin.z.to_bits(),
        d.dir.x.to_bits(),
        d.dir.z.to_bits(),
        d.length.to_bits(),
        d.depth.to_bits(),
        u32::from(finish),
    ])
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BendKey([u32; 7]);

fn bend_key(b: Bend) -> BendKey {
    BendKey([
        b.center.x.to_bits(),
        b.center.y.to_bits(),
        b.center.z.to_bits(),
        b.radius.to_bits(),
        b.top.to_bits(),
        b.bottom.to_bits(),
        u32::from(b.flip),
    ])
}

struct CachedDeck {
    key: DeckKey,
    mesh: Mesh,
    top_tex: Option<Mesh>,
    center: Vec3,
    radius: f32,
}

struct CachedBend {
    key: BendKey,
    high: Mesh,
    low: Mesh,
    center: Vec3,
    radius: f32,
}

fn empty_mesh() -> Mesh {
    Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        texture: None,
    }
}

fn build_deck(d: Deck, finish: bool, deck_top_tex: Option<&Texture2D>) -> CachedDeck {
    let mut mesh = empty_mesh();
    let half = d.width / 2.;
    let across = d.across();
    let a = d.point(-half, 0.);
    let w = across * d.width;
    let l = d.point(-half, d.length) - a;
    let down = -d.normal() * d.depth;
    let wall = d.depth > 2.;
    let ramp = d.grade > 0.;
    let use_deck_tex = !wall && !ramp && deck_top_tex.is_some();

    let side_color = if wall { ORANGE } else { INK };
    let end_color = Color::from_hex(0x415879);
    push_quad(&mut mesh, a, l, down, side_color);
    push_quad(&mut mesh, a + w, l, down, side_color);
    push_quad(&mut mesh, a, w, down, end_color);
    push_quad(&mut mesh, a + l, w, down, end_color);
    push_quad(&mut mesh, a + down, w, l, INK);

    let top_tex = if use_deck_tex {
        let tex = deck_top_tex.unwrap().clone();
        // deck_top.png has a 3x3 hand-drawn grid; 1 repeat per 6m x 6m gives ~2m squares.
        let u_max = d.width / 6.0;
        let v_max = d.length / 6.0;
        let c: [u8; 4] = WHITE.into();
        let n = Vec4::ZERO;
        Some(Mesh {
            vertices: vec![
                Vertex { position: a, uv: vec2(0., 0.), color: c, normal: n },
                Vertex { position: a + w, uv: vec2(u_max, 0.), color: c, normal: n },
                Vertex { position: a + w + l, uv: vec2(u_max, v_max), color: c, normal: n },
                Vertex { position: a + l, uv: vec2(0., v_max), color: c, normal: n },
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            texture: Some(tex),
        })
    } else {
        push_quad(
            &mut mesh,
            a,
            w,
            l,
            if ramp {
                Color::from_hex(0x145476)
            } else {
                Color::from_hex(0xeff7ff)
            },
        );
        None
    };

    let up = d.normal() * 0.015;
    // Skip invisible top grid lines on tall walls or when custom deck_top.png replaces flat pads.
    if !wall && !use_deck_tex {
        let line = if ramp {
            Color::from_hex(0x216c88)
        } else {
            Color::from_hex(0xb2cadd)
        };
        for n in 1..(d.length / 2.).ceil() as i32 {
            push_quad(
                &mut mesh,
                a + up + l * (2. * n as f32 / d.length),
                w,
                l * 0.025 / d.length,
                line,
            );
        }
        for n in 1..(d.width / 2.).ceil() as i32 {
            push_quad(
                &mut mesh,
                a + up + w * (2. * n as f32 / d.width),
                l,
                w * 0.025 / d.width,
                line,
            );
        }
    }

    for side in [-1., 1.] {
        let edge = d.point(side * half, 0.);
        push_quad(
            &mut mesh,
            edge + up * 2.,
            l,
            -side * across * 0.19,
            if ramp {
                MINT
            } else {
                Color::from_hex(0x2685b4)
            },
        );
        // Offset side trim outward to avoid coplanar z-fighting against wall/deck faces.
        let trim_out = side * across * 0.02;
        if wall {
            push_quad(
                &mut mesh,
                edge + trim_out + down * (0.45 / d.depth),
                l,
                down * (0.32 / d.depth),
                Color::from_hex(0x9c5b22),
            );
        } else {
            push_quad(&mut mesh, edge + trim_out + down * 0.17, l, down * 0.09, MINT);
        }
        if ramp {
            let mut z = 1.;
            while z < d.length - 1.6 {
                let p = d.point(side * half * 0.65, z);
                push_quad(
                    &mut mesh,
                    p + up * 3.,
                    d.point(0., z + 1.4) - p,
                    l * 0.55 / d.length,
                    MINT,
                );
                z += 4.;
            }
        }
    }

    if finish {
        for n in 0..d.width as i32 {
            for j in 0..2 {
                if (n + j) % 2 == 0 {
                    push_quad(
                        &mut mesh,
                        d.point(n as f32 - half, d.length / 2. - 1. + j as f32) + up * 3.,
                        across,
                        d.dir,
                        INK,
                    );
                }
            }
        }
    }

    let along_len = d.along_len();
    let center = d.origin + d.along() * (along_len * 0.5) + down * 0.5;
    let radius = 0.5 * (d.width * d.width + along_len * along_len + d.depth * d.depth).sqrt();
    CachedDeck {
        key: deck_key(d, finish),
        mesh,
        top_tex,
        center,
        radius,
    }
}

fn build_bend_lod(b: Bend, steps: usize) -> Mesh {
    let mut mesh = empty_mesh();
    let down = Vec3::Y * (b.bottom - b.top);
    let inner = b.radius;
    let outer = b.radius + b.thickness;
    let outer_color = Color::from_hex(0x9c5b22);
    let top_color = Color::from_hex(0xeff7ff);
    let trim_top_color = Color::from_hex(0x2685b4);
    let trim = Vec3::Y * 0.32;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let a0 = b.start + (b.end - b.start) * t0;
        let a1 = b.start + (b.end - b.start) * t1;
        let it0 = b.point(a0, inner, b.top);
        let it1 = b.point(a1, inner, b.top);
        let ot0 = b.point(a0, outer, b.top);
        let ot1 = b.point(a1, outer, b.top);
        let tt0 = b.point(a0, inner - 0.02, b.top);
        let tt1 = b.point(a1, inner - 0.02, b.top);
        push_quad(&mut mesh, it0, it1 - it0, down, ORANGE);
        push_quad(&mut mesh, ot0, ot1 - ot0, down, outer_color);
        push_quad(&mut mesh, it0, ot0 - it0, it1 - it0, top_color);
        push_quad(&mut mesh, it0 + down, ot0 - it0, it1 - it0, INK);
        push_quad(&mut mesh, tt0, tt1 - tt0, -trim, trim_top_color);
        push_quad(&mut mesh, tt0 + down, tt1 - tt0, trim, outer_color);
    }
    let cap_color = Color::from_hex(0x415879);
    for a in [b.start, b.end] {
        let i0 = b.point(a, inner, b.top);
        let o0 = b.point(a, outer, b.top);
        push_quad(&mut mesh, i0, o0 - i0, down, cap_color);
    }
    mesh
}

fn build_bend(b: Bend) -> CachedBend {
    let mid_y = (b.top + b.bottom) * 0.5;
    let half_h = (b.top - b.bottom) * 0.5;
    let outer = b.radius + b.thickness;
    CachedBend {
        key: bend_key(b),
        high: build_bend_lod(b, 36),
        low: build_bend_lod(b, 12),
        center: vec3(b.center.x, mid_y, b.center.z),
        radius: (outer * outer + half_h * half_h).sqrt(),
    }
}

fn build_spires() -> Mesh {
    let mut mesh = empty_mesh();
    let cap_color = Color::from_hex(0xe4f6ff);
    // 80 spires x 5 faces (no bottom) = 2400 indices (fits in one default draw call).
    for i in 0..80 {
        let n = i as f32;
        let ray = forward(n * 2.4);
        let dist = 115. + (n * 31.).rem_euclid(160.);
        let top = -63. + (n * 7.7).sin() * 25.;
        let p = ray * dist + Vec3::Y * top;
        let size = 12. + (n * 7.).rem_euclid(19.);
        let half = size * 0.5;
        let h = Vec3::Y * 130.;
        let base = p - h - vec3(half, 0., half);
        let sx = Vec3::X * size;
        let sz = Vec3::Z * size;
        let c = Color::new(0.49 + dist / 900., 0.74 + dist / 1600., 0.96, 1.);
        push_quad(&mut mesh, base, sx, h, c);
        push_quad(&mut mesh, base + sz, sx, h, c);
        push_quad(&mut mesh, base, sz, h, c);
        push_quad(&mut mesh, base + sx, sz, h, c);
        push_quad(&mut mesh, base + h, sx, sz, cap_color);
    }
    mesh
}

// Keep each mesh safely under Macroquad's default QuadGl batch cap (10k verts / 5k indices).
const ARMADA_CHUNK_VERTS: usize = 2800;
const ARMADA_CHUNK_INDICES: usize = 4200;

#[inline]
fn ensure_chunk(chunks: &mut Vec<Mesh>, add_verts: usize, add_indices: usize) -> &mut Mesh {
    let need_new = chunks.last().is_none_or(|m| {
        m.vertices.len() + add_verts > ARMADA_CHUNK_VERTS
            || m.indices.len() + add_indices > ARMADA_CHUNK_INDICES
    });
    if need_new {
        chunks.push(empty_mesh());
    }
    chunks.last_mut().unwrap()
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn push_aquad(
    chunks: &mut Vec<Mesh>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    c0: Color,
    c1: Color,
    hub: Vec3,
    spin: f32,
    glow_mode: f32,
    phase: f32,
    bob: f32,
) {
    let mesh = ensure_chunk(chunks, 4, 6);
    let base = mesh.vertices.len() as u16;
    let ca: [u8; 4] = c0.into();
    let cb: [u8; 4] = c1.into();
    let n = vec4(spin, glow_mode, phase, bob);
    for (p, col) in [(p0, ca), (p1, ca), (p2, cb), (p3, cb)] {
        let uv = if spin.abs() > 0.01 {
            vec2(p.x - hub.x, p.z - hub.z)
        } else {
            Vec2::ZERO
        };
        mesh.vertices.push(Vertex {
            position: p,
            uv,
            color: col,
            normal: n,
        });
    }
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn push_abox(
    mesh: &mut Vec<Mesh>,
    center: Vec3,
    across: Vec3,
    dir: Vec3,
    size: Vec3,
    top_col: Color,
    side_col: Color,
    bot_col: Color,
    glow_mode: f32,
    phase: f32,
    bob: f32,
) {
    let u = across * size.x;
    let v = Vec3::Y * size.y;
    let w = dir * size.z;
    let a = center - (u + v + w) * 0.5;
    push_aquad(mesh, a, a + u, a + u + w, a + w, bot_col, bot_col, center, 0., glow_mode, phase, bob);
    push_aquad(
        mesh,
        a + v,
        a + u + v,
        a + u + v + w,
        a + v + w,
        top_col,
        top_col,
        center,
        0.,
        glow_mode,
        phase,
        bob,
    );
    push_aquad(mesh, a, a + u, a + u + v, a + v, side_col, side_col, center, 0., glow_mode, phase, bob);
    push_aquad(
        mesh,
        a + w,
        a + u + w,
        a + u + v + w,
        a + v + w,
        side_col,
        side_col,
        center,
        0.,
        glow_mode,
        phase,
        bob,
    );
    push_aquad(mesh, a, a + w, a + w + v, a + v, side_col, side_col, center, 0., glow_mode, phase, bob);
    push_aquad(
        mesh,
        a + u,
        a + u + w,
        a + u + w + v,
        a + u + v,
        side_col,
        side_col,
        center,
        0.,
        glow_mode,
        phase,
        bob,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_drone(
    solid: &mut Vec<Mesh>,
    beams: &mut Vec<Mesh>,
    center: Vec3,
    yaw: f32,
    scale: f32,
    is_saw: bool,
    detailed: bool,
    phase: f32,
) {
    let dir = forward(yaw);
    let across = Vec3::Y.cross(dir);
    let bob = 1.6 * scale;

    // Palette inspired by industrial construction machinery with alarm beacons.
    let yellow_hi = Color::from_hex(0xf2a91f);
    let yellow_mid = Color::from_hex(0xd68414);
    let yellow_dk = Color::from_hex(0x9b550c);
    let gunmetal = Color::from_hex(0x363b45);
    let dark_steel = Color::from_hex(0x23272f);
    let red_beacon = Color::from_hex(0xff2820);
    let orange_panel = Color::from_hex(0xff741c);
    let saw_edge = Color::from_hex(0xd8e1eb);
    let saw_core = Color::from_hex(0x8894a3);
    let drill_hi = Color::from_hex(0xc4ced9);
    let drill_lo = Color::from_hex(0x4b5461);

    // Central construction-yellow chassis hub
    push_abox(
        solid,
        center,
        across,
        dir,
        vec3(4.6, 2.8, 4.2) * scale,
        yellow_hi,
        yellow_mid,
        yellow_dk,
        0.,
        phase,
        bob,
    );

    // Left & right outrigger arms + glowing orange hazard light vents
    for s in [-1., 1.] {
        let arm_pos = center + across * (s * 4.5 * scale) + Vec3::Y * (0.25 * scale);
        push_abox(
            solid,
            arm_pos,
            across,
            dir,
            vec3(4.8, 1.3, 1.6) * scale,
            yellow_mid,
            gunmetal,
            dark_steel,
            0.,
            phase,
            bob,
        );
        if detailed {
            // Vertical outer thruster strut
            let wing_pos = center + across * (s * 6.5 * scale) - Vec3::Y * (0.55 * scale);
            push_abox(
                solid,
                wing_pos,
                across,
                dir,
                vec3(1.5, 2.6, 2.2) * scale,
                yellow_hi,
                yellow_dk,
                dark_steel,
                0.,
                phase,
                bob,
            );
            // Glowing orange-red hazard side panels
            push_abox(
                solid,
                wing_pos + across * (s * 0.2 * scale) + Vec3::Y * (0.15 * scale),
                across,
                dir,
                vec3(1.65, 1.05, 1.2) * scale,
                orange_panel,
                orange_panel,
                orange_panel,
                2.,
                phase,
                bob,
            );
        } else {
            // Compact glowing orange tip for distant rings
            push_abox(
                solid,
                center + across * (s * 6.4 * scale),
                across,
                dir,
                vec3(1.3, 1.4, 1.5) * scale,
                orange_panel,
                orange_panel,
                orange_panel,
                2.,
                phase,
                bob,
            );
        }
    }

    // Center front/back warm orange warning visor slits (visible from any angle)
    push_abox(
        solid,
        center + Vec3::Y * (0.1 * scale),
        across,
        dir,
        vec3(2.8, 0.95, 4.45) * scale,
        orange_panel,
        orange_panel,
        orange_panel,
        2.,
        phase,
        bob,
    );

    // Top red flashing alarm beacon (skip dark collar on distant rings to cut vertex count).
    if detailed {
        push_abox(
            solid,
            center + Vec3::Y * (1.65 * scale),
            across,
            dir,
            vec3(2.0, 0.55, 2.0) * scale,
            dark_steel,
            gunmetal,
            dark_steel,
            0.,
            phase,
            bob,
        );
    }
    push_abox(
        solid,
        center + Vec3::Y * (2.55 * scale),
        across,
        dir,
        vec3(1.35, 1.45, 1.35) * scale,
        red_beacon,
        red_beacon,
        red_beacon,
        1.,
        phase,
        bob,
    );

    // Spinning metal saw blade OR stepped conical drill bit underneath
    if is_saw {
        let saw_y = center.y - 2.0 * scale;
        let hub = vec3(center.x, saw_y, center.z);
        let spin = 7.5 + (phase * 3.7).sin().abs() * 3.5;
        let r_in = 1.6 * scale;
        let r_out = 5.4 * scale;
        let teeth = if detailed { 12 } else { 6 };
        let thick = Vec3::Y * (0.34 * scale);
        for i in 0..teeth {
            let a0 = (i as f32 / teeth as f32) * std::f32::consts::TAU;
            let a1 = ((i as f32 + 0.62) / teeth as f32) * std::f32::consts::TAU;
            let a_tip = ((i as f32 + 0.92) / teeth as f32) * std::f32::consts::TAU;
            let d0 = vec3(a0.cos(), 0., a0.sin());
            let d1 = vec3(a1.cos(), 0., a1.sin());
            let dt = vec3(a_tip.cos(), 0., a_tip.sin());
            let p0 = hub + d0 * r_in;
            let p1 = hub + d1 * r_in;
            let o0 = hub + d0 * r_out;
            let ot = hub + dt * (r_out * 1.15);
            // Blade sector (double-sided in Macroquad)
            push_aquad(solid, p0, p1, ot, o0, saw_core, saw_edge, hub, spin, 0., phase, bob);
            if detailed {
                push_aquad(
                    solid,
                    p0 - thick,
                    p1 - thick,
                    ot - thick,
                    o0 - thick,
                    dark_steel,
                    saw_edge,
                    hub,
                    spin,
                    0.,
                    phase,
                    bob,
                );
            }
        }
    } else {
        // Stepped conical steel drill bit
        let spin = -10.5 - (phase * 2.9).cos().abs() * 3.5;
        let hub = vec3(center.x, center.y - 1.5 * scale, center.z);
        let tiers = if detailed { 4 } else { 2 };
        let sides = if detailed { 6 } else { 4 };
        let total_h = 5.4 * scale;
        let step_h = total_h / tiers as f32;
        for t in 0..tiers {
            let f0 = t as f32 / tiers as f32;
            let f1 = (t + 1) as f32 / tiers as f32;
            let r0 = (1.95 * (1. - f0 * 0.78) + 0.14) * scale;
            let r1 = (1.95 * (1. - f1 * 0.88) + 0.05) * scale;
            let y0 = hub.y - f0 * total_h;
            let y1 = hub.y - f1 * total_h;
            let c_top = if t % 2 == 0 { drill_hi } else { drill_lo };
            let c_bot = if t % 2 == 0 { drill_lo } else { drill_hi };
            let twist = t as f32 * 0.45;
            for i in 0..sides {
                let a0 = twist + (i as f32 / sides as f32) * std::f32::consts::TAU;
                let a1 = twist + ((i + 1) as f32 / sides as f32) * std::f32::consts::TAU;
                let p0 = vec3(center.x + a0.cos() * r0, y0, center.z + a0.sin() * r0);
                let p1 = vec3(center.x + a1.cos() * r0, y0, center.z + a1.sin() * r0);
                let q1 = vec3(center.x + a1.cos() * r1, y1, center.z + a1.sin() * r1);
                let q0 = vec3(center.x + a0.cos() * r1, y1, center.z + a0.sin() * r1);
                push_aquad(solid, p0, p1, q1, q0, c_top, c_bot, hub, spin, 0., phase, bob);
            }
            let _ = step_h;
        }
    }

    // Warm downward volumetric searchlight beam cone (1 translucent draw call for all drones)
    let beam_top_y = center.y - 1.5 * scale;
    let beam_bot_y = beam_top_y - (if detailed { 34. } else { 28. }) * scale;
    let r_top = 1.6 * scale;
    let r_bot = (if is_saw { 8.4 } else { 6.2 }) * scale;
    let beam_top = Color::new(1.0, 0.87, 0.56, if detailed { 0.34 } else { 0.24 });
    let beam_bot = Color::new(1.0, 0.82, 0.48, 0.0);
    let b_sides = if detailed { 4 } else { 3 };
    for i in 0..b_sides {
        let a0 = yaw + (i as f32 / b_sides as f32) * std::f32::consts::TAU;
        let a1 = yaw + ((i + 1) as f32 / b_sides as f32) * std::f32::consts::TAU;
        let t0 = vec3(center.x + a0.cos() * r_top, beam_top_y, center.z + a0.sin() * r_top);
        let t1 = vec3(center.x + a1.cos() * r_top, beam_top_y, center.z + a1.sin() * r_top);
        let b1 = vec3(center.x + a1.cos() * r_bot, beam_bot_y, center.z + a1.sin() * r_bot);
        let b0 = vec3(center.x + a0.cos() * r_bot, beam_bot_y, center.z + a0.sin() * r_bot);
        push_aquad(beams, t0, t1, b1, b0, beam_top, beam_bot, center, 0., 0., phase, bob);
    }
}

const ARMADA_SECTORS: usize = 8;

struct ArmadaSector {
    solid: Vec<Mesh>,
    beams: Vec<Mesh>,
    center: Vec3,
    radius: f32,
}

fn build_armada() -> Vec<ArmadaSector> {
    let mut sector_solid: Vec<Vec<Mesh>> = (0..ARMADA_SECTORS).map(|_| Vec::new()).collect();
    let mut sector_beams: Vec<Vec<Mesh>> = (0..ARMADA_SECTORS).map(|_| Vec::new()).collect();
    let mut min_b = [vec3(f32::MAX, f32::MAX, f32::MAX); ARMADA_SECTORS];
    let mut max_b = [vec3(f32::MIN, f32::MIN, f32::MIN); ARMADA_SECTORS];

    // Staggered concentric rings covering the full 360-degree sky dome, bucketed into
    // 8 angular sectors so off-screen drones and translucent beams are frustum-culled.
    let rings: [(usize, f32, f32, f32, f32, f32, bool); 5] = [
        (10, 34., 54., 16., 10., 1.40, true),
        (20, 74., 104., 14., 18., 1.25, true),
        (28, 126., 168., 10., 28., 1.15, false),
        (36, 192., 248., -2., 34., 1.10, false),
        (42, 274., 344., -18., 30., 1.05, false),
    ];
    let mut idx = 0usize;
    for (ring_i, (count, r_min, r_max, base_y, y_spread, scale, detailed)) in
        rings.into_iter().enumerate()
    {
        for i in 0..count {
            let frac = i as f32 / count as f32;
            let phase = (idx as f32 * 0.618_034).fract();
            let ang = (frac * std::f32::consts::TAU
                + ring_i as f32 * 0.37
                + (phase - 0.5) * (std::f32::consts::TAU / count as f32) * 0.35)
                .rem_euclid(std::f32::consts::TAU);
            let sec = ((ang / std::f32::consts::TAU) * ARMADA_SECTORS as f32)
                .floor() as usize
                % ARMADA_SECTORS;
            let r = r_min + (r_max - r_min) * ((idx as f32 * 0.371_9).fract());
            let y = base_y + ((idx as f32 * 0.754_8).fract() - 0.35) * y_spread;
            let pos = vec3(ang.sin() * r, y, ang.cos() * r);
            // Orient drones slightly inward toward the center so beams/arms frame dramatically.
            let yaw = (-pos.x).atan2(-pos.z) + (phase - 0.5) * 0.45;
            let is_saw = (i + ring_i) % 2 == 0;
            push_drone(
                &mut sector_solid[sec],
                &mut sector_beams[sec],
                pos,
                yaw,
                scale,
                is_saw,
                detailed,
                phase,
            );
            // Include drone arms, hover bob, and downward beam length in sector bounds.
            let pad_xz = 10. * scale;
            let beam_drop = (if detailed { 36. } else { 30. }) * scale;
            let lo = pos - vec3(pad_xz, beam_drop, pad_xz);
            let hi = pos + vec3(pad_xz, 6. * scale, pad_xz);
            min_b[sec] = min_b[sec].min(lo);
            max_b[sec] = max_b[sec].max(hi);
            idx += 1;
        }
    }
    sector_solid
        .into_iter()
        .zip(sector_beams)
        .enumerate()
        .filter(|(_, (s, _))| !s.is_empty())
        .map(|(sec, (solid, beams))| {
            let center = (min_b[sec] + max_b[sec]) * 0.5;
            let radius = (max_b[sec] - min_b[sec]).length() * 0.5;
            ArmadaSector {
                solid,
                beams,
                center,
                radius,
            }
        })
        .collect()
}

struct Frustum {
    pos: Vec3,
    fwd: Vec3,
    right: Vec3,
    up: Vec3,
    tan_h: f32,
    sec_h: f32,
    tan_v: f32,
    sec_v: f32,
    far: f32,
}

impl Frustum {
    fn from_camera(cam: &Camera3D, far: f32) -> Self {
        let aspect = (screen_width() / screen_height().max(1.)).max(0.1);
        let fwd = (cam.target - cam.position).normalize_or_zero();
        let right = fwd.cross(cam.up).normalize_or_zero();
        let up = right.cross(fwd);
        let tan_v = (cam.fovy * 0.5).tan();
        let sec_v = (1. + tan_v * tan_v).sqrt();
        let tan_h = tan_v * aspect;
        let sec_h = (1. + tan_h * tan_h).sqrt();
        Self {
            pos: cam.position,
            fwd,
            right,
            up,
            tan_h,
            sec_h,
            tan_v,
            sec_v,
            far,
        }
    }

    #[inline]
    fn sees_sphere(&self, center: Vec3, radius: f32) -> bool {
        let to = center - self.pos;
        let z = to.dot(self.fwd);
        if z < -radius || z > self.far + radius {
            return false;
        }
        if to.dot(self.right).abs() > z * self.tan_h + radius * self.sec_h {
            return false;
        }
        if to.dot(self.up).abs() > z * self.tan_v + radius * self.sec_v {
            return false;
        }
        true
    }
}

const DECK_TOP_PNG: &[u8] = include_bytes!("../assets/textures/deck_top.png");

fn load_optional_tex(path: &str, fallback: &[u8]) -> Option<Texture2D> {
    let owned = std::fs::read(path).ok();
    let bytes = owned.as_deref().unwrap_or(fallback);
    if bytes.is_empty() {
        return None;
    }
    let tex = Texture2D::from_file_with_format(bytes, Some(ImageFormat::Png));
    tex.set_filter(FilterMode::Linear);
    unsafe {
        let gl = macroquad::window::get_internal_gl();
        gl.quad_context.texture_set_wrap(
            tex.raw_miniquad_id(),
            macroquad::miniquad::TextureWrap::Repeat,
            macroquad::miniquad::TextureWrap::Repeat,
        );
    }
    if owned.is_some() {
        println!("[ASSET] loaded custom texture: {path}");
    }
    Some(tex)
}

pub struct Renderer {
    fog: Option<Material>,
    tex_fog: Option<Material>,
    deck_top_tex: Option<Texture2D>,
    armada_mat: Option<Material>,
    beam_mat: Option<Material>,
    spires: Mesh,
    armada: Vec<ArmadaSector>,
    visible_sectors: Vec<usize>,
    visible_decks: Vec<usize>,
    sky: Mesh,
    sky_size: (f32, f32),
    sky_survival: bool,
    decks: VecDeque<CachedDeck>,
    bends: VecDeque<CachedBend>,
    gates: Mesh,
    spectate: bool,
    clock: f32,
}

impl Renderer {
    pub fn new() -> Self {
        let fog = load_material(
            ShaderSource::Glsl {
                vertex: FOG_VERTEX,
                fragment: FOG_FRAGMENT,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    depth_write: true,
                    depth_test: Comparison::LessOrEqual,
                    color_blend: None,
                    ..Default::default()
                },
                uniforms: vec![
                    UniformDesc::new("u_offset", UniformType::Float3),
                    UniformDesc::new("u_cam", UniformType::Float3),
                    UniformDesc::new("u_fog", UniformType::Float2),
                    UniformDesc::new("u_fog_color", UniformType::Float3),
                ],
                ..Default::default()
            },
        )
        .ok();
        let tex_fog = load_material(
            ShaderSource::Glsl {
                vertex: TEX_FOG_VERTEX,
                fragment: TEX_FOG_FRAGMENT,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    depth_write: true,
                    depth_test: Comparison::LessOrEqual,
                    color_blend: None,
                    ..Default::default()
                },
                uniforms: vec![
                    UniformDesc::new("u_offset", UniformType::Float3),
                    UniformDesc::new("u_cam", UniformType::Float3),
                    UniformDesc::new("u_fog", UniformType::Float2),
                    UniformDesc::new("u_fog_color", UniformType::Float3),
                ],
                ..Default::default()
            },
        )
        .ok();
        let deck_top_tex = load_optional_tex("assets/textures/deck_top.png", DECK_TOP_PNG);
        let armada_mat = load_material(
            ShaderSource::Glsl {
                vertex: ARMADA_VERTEX,
                fragment: ARMADA_FRAGMENT,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    depth_write: true,
                    depth_test: Comparison::LessOrEqual,
                    color_blend: None,
                    ..Default::default()
                },
                uniforms: vec![
                    UniformDesc::new("u_offset", UniformType::Float3),
                    UniformDesc::new("u_cam", UniformType::Float3),
                    UniformDesc::new("u_fog", UniformType::Float2),
                    UniformDesc::new("u_fog_color", UniformType::Float3),
                    UniformDesc::new("u_time", UniformType::Float1),
                    UniformDesc::new("u_urgency", UniformType::Float1),
                ],
                ..Default::default()
            },
        )
        .ok();
        let beam_mat = load_material(
            ShaderSource::Glsl {
                vertex: BEAM_VERTEX,
                fragment: BEAM_FRAGMENT,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    depth_write: false,
                    depth_test: Comparison::LessOrEqual,
                    color_blend: Some(macroquad::miniquad::BlendState::new(
                        macroquad::miniquad::Equation::Add,
                        macroquad::miniquad::BlendFactor::Value(
                            macroquad::miniquad::BlendValue::SourceAlpha,
                        ),
                        macroquad::miniquad::BlendFactor::OneMinusValue(
                            macroquad::miniquad::BlendValue::SourceAlpha,
                        ),
                    )),
                    ..Default::default()
                },
                uniforms: vec![
                    UniformDesc::new("u_offset", UniformType::Float3),
                    UniformDesc::new("u_cam", UniformType::Float3),
                    UniformDesc::new("u_fog", UniformType::Float2),
                    UniformDesc::new("u_time", UniformType::Float1),
                    UniformDesc::new("u_urgency", UniformType::Float1),
                ],
                ..Default::default()
            },
        )
        .ok();
        if let Some(mat) = &fog {
            mat.set_uniform(
                "u_fog_color",
                vec3(SKY_HORIZON.r, SKY_HORIZON.g, SKY_HORIZON.b),
            );
        }
        let armada = build_armada();
        Self {
            fog,
            tex_fog,
            deck_top_tex,
            armada_mat,
            beam_mat,
            spires: build_spires(),
            armada,
            visible_sectors: Vec::with_capacity(ARMADA_SECTORS),
            visible_decks: Vec::with_capacity(128),
            sky: Mesh {
                vertices: vec![
                    Vertex::new(0., 0., 0., 0., 0., SKY_TOP),
                    Vertex::new(1., 0., 0., 0., 0., SKY_TOP),
                    Vertex::new(1., 1., 0., 0., 0., SKY_HORIZON),
                    Vertex::new(0., 1., 0., 0., 0., SKY_HORIZON),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                texture: None,
            },
            sky_size: (0., 0.),
            sky_survival: false,
            decks: VecDeque::new(),
            bends: VecDeque::new(),
            gates: empty_mesh(),
            spectate: false,
            clock: 0.,
        }
    }

    pub fn set_spectate(&mut self, on: bool) {
        self.spectate = on;
    }

    fn sync_decks(&mut self, c: &Course) {
        let last = c.decks.len().saturating_sub(1);
        let finish_flag = |idx: usize| idx == last && !c.survival;
        if c.decks.is_empty() {
            self.decks.clear();
            return;
        }
        let first_key = deck_key(c.decks[0], finish_flag(0));
        while let Some(front) = self.decks.front() {
            if front.key == first_key {
                break;
            }
            self.decks.pop_front();
        }
        // If course switched to a shorter track with the same starting pad, verify tail key too.
        if self.decks.len() > c.decks.len() {
            self.decks.clear();
        } else if !self.decks.is_empty() {
            let check = self.decks.len() - 1;
            if self.decks[check].key != deck_key(c.decks[check], finish_flag(check)) {
                self.decks.clear();
            }
        }
        while self.decks.len() < c.decks.len() {
            let idx = self.decks.len();
            self.decks.push_back(build_deck(
                c.decks[idx],
                finish_flag(idx),
                self.deck_top_tex.as_ref(),
            ));
        }
    }

    fn sync_bends(&mut self, c: &Course) {
        let count = usize::from(c.bend.is_some()) + c.bends.len();
        if count == 0 {
            self.bends.clear();
            return;
        }
        let get = |idx: usize| -> Bend {
            match c.bend {
                Some(b) if idx == 0 => b,
                Some(_) => c.bends[idx - 1],
                None => c.bends[idx],
            }
        };
        let first_key = bend_key(get(0));
        while let Some(front) = self.bends.front() {
            if front.key == first_key {
                break;
            }
            self.bends.pop_front();
        }
        if self.bends.len() > count {
            self.bends.clear();
        } else if !self.bends.is_empty() {
            let check = self.bends.len() - 1;
            if self.bends[check].key != bend_key(get(check)) {
                self.bends.clear();
            }
        }
        while self.bends.len() < count {
            self.bends.push_back(build_bend(get(self.bends.len())));
        }
    }

    pub fn scene(&mut self, c: &Course, r: &Run, profile: &Profile, id: usize, preview: bool, alpha: f32) {
        let render_dist = profile.render_dist.clamp(120., 600.);
        let mut camera = if preview {
            let d = c.decks.iter().find(|d| d.grade > 0.).unwrap();
            let focus = d.point(0., d.length * 0.42);
            Camera3D {
                position: focus + vec3(-21., 16., -21.),
                target: focus + vec3(9., 0., -7.),
                up: Vec3::Y,
                fovy: 0.98,
                ..Default::default()
            }
        } else if self.spectate {
            let eye = r.previous_eye.lerp(r.eye_pos(), alpha);
            let f = forward(r.yaw);
            let side_shift = if r.wall_glide {
                r.wall_normal * 2.0
            } else {
                Vec3::ZERO
            };
            Camera3D {
                position: eye - f * 5.2 + Vec3::Y * 1.9 + side_shift,
                target: eye + f * 8.0 - Vec3::Y * 0.4,
                up: Vec3::Y,
                fovy: profile.fov.to_radians(),
                ..Default::default()
            }
        } else {
            player_camera(r, profile.fov, alpha)
        };
        // Larger z_near gives ~15x better depth precision on potato 16/24-bit depth buffers.
        camera.z_near = 0.15;
        camera.z_far = if c.survival {
            (render_dist + 260.).max(540.)
        } else {
            (render_dist + 200.).max(450.)
        };

        self.clock += get_frame_time().min(0.1);
        let (sky_top, sky_hor) = if c.survival {
            (SURVIVE_SKY_TOP, SURVIVE_SKY_HORIZON)
        } else {
            (SKY_TOP, SKY_HORIZON)
        };
        if self.sky_survival != c.survival {
            self.sky_survival = c.survival;
            let tc: [u8; 4] = sky_top.into();
            let hc: [u8; 4] = sky_hor.into();
            self.sky.vertices[0].color = tc;
            self.sky.vertices[1].color = tc;
            self.sky.vertices[2].color = hc;
            self.sky.vertices[3].color = hc;
        }
        clear_background(sky_top);
        let (w, h) = (screen_width(), screen_height());
        if self.sky_size != (w, h) {
            self.sky_size = (w, h);
            self.sky.vertices[1].position.x = w;
            self.sky.vertices[2].position.x = w;
            self.sky.vertices[2].position.y = h;
            self.sky.vertices[3].position.y = h;
        }
        draw_mesh(&self.sky);

        set_camera(&camera);
        let frustum = Frustum::from_camera(&camera, render_dist);
        self.sync_decks(c);
        self.sync_bends(c);

        let cutoff = (c.survival && !preview).then(|| c.erase_y(r.ticks as f32 * DT));
        let horizon_vec = vec3(sky_hor.r, sky_hor.g, sky_hor.b);

        if let Some(mat) = &self.fog {
            gl_use_material(mat);
            mat.set_uniform("u_fog_color", horizon_vec);
            mat.set_uniform("u_cam", camera.position);
            mat.set_uniform("u_offset", camera.position);
            mat.set_uniform("u_fog", vec2(150., 380.));
            draw_mesh(&self.spires);
            mat.set_uniform("u_offset", Vec3::ZERO);
            mat.set_uniform("u_fog", vec2(render_dist * 0.42, render_dist * 0.96));
        }

        // Survival sky armada: frustum-cull 8 angular sectors so off-screen drones
        // and translucent beams skip the GPU completely (huge win on fanless laptops).
        if c.survival {
            let gap = cutoff.map_or(28., |y| y - camera.position.y);
            let urgency = ((36. - gap.max(0.)) / 36.).clamp(0., 1.);
            let fleet_y = if preview {
                camera.position.y + 8.
            } else {
                let erase_y = cutoff.unwrap_or(camera.position.y + 18.);
                (erase_y + 14.).clamp(camera.position.y + 8., camera.position.y + 52.)
            };
            let fleet_offset = vec3(camera.position.x, fleet_y, camera.position.z);
            let armada_frustum = Frustum::from_camera(&camera, 410.);
            self.visible_sectors.clear();
            for (idx, sec) in self.armada.iter().enumerate() {
                if armada_frustum.sees_sphere(fleet_offset + sec.center, sec.radius) {
                    self.visible_sectors.push(idx);
                }
            }
            if !self.visible_sectors.is_empty() {
                if let Some(mat) = &self.armada_mat {
                    gl_use_material(mat);
                    mat.set_uniform("u_offset", fleet_offset);
                    mat.set_uniform("u_cam", camera.position);
                    mat.set_uniform("u_fog", vec2(95., 385.));
                    mat.set_uniform("u_fog_color", horizon_vec);
                    mat.set_uniform("u_time", self.clock);
                    mat.set_uniform("u_urgency", urgency);
                    for &idx in &self.visible_sectors {
                        for chunk in &self.armada[idx].solid {
                            draw_mesh(chunk);
                        }
                    }
                }
                if let Some(mat) = &self.beam_mat {
                    gl_use_material(mat);
                    mat.set_uniform("u_offset", fleet_offset);
                    mat.set_uniform("u_cam", camera.position);
                    mat.set_uniform("u_fog", vec2(95., 365.));
                    mat.set_uniform("u_time", self.clock);
                    mat.set_uniform("u_urgency", urgency);
                    for &idx in &self.visible_sectors {
                        for chunk in &self.armada[idx].beams {
                            draw_mesh(chunk);
                        }
                    }
                }
                if let Some(mat) = &self.fog {
                    gl_use_material(mat);
                }
            }
        }

        // Single-pass frustum culling: record visible deck indices once instead of twice.
        self.visible_decks.clear();
        let mut drawn_tex = false;
        for (idx, (d, cd)) in c.decks.iter().zip(self.decks.iter()).enumerate() {
            if cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
                continue;
            }
            if !frustum.sees_sphere(cd.center, cd.radius) {
                continue;
            }
            draw_mesh(&cd.mesh);
            if cd.top_tex.is_some() {
                drawn_tex = true;
                self.visible_decks.push(idx);
            }
        }
        if drawn_tex && let Some(mat) = &self.tex_fog {
            gl_use_material(mat);
            mat.set_uniform("u_fog_color", horizon_vec);
            mat.set_uniform("u_cam", camera.position);
            mat.set_uniform("u_offset", Vec3::ZERO);
            mat.set_uniform("u_fog", vec2(render_dist * 0.42, render_dist * 0.96));
            for &idx in &self.visible_decks {
                if let Some(top_mesh) = &self.decks[idx].top_tex {
                    draw_mesh(top_mesh);
                }
            }
            if let Some(fog_mat) = &self.fog {
                gl_use_material(fog_mat);
            }
        }
        for cb in &self.bends {
            if cutoff.is_some_and(|y| cb.center.y > y) {
                continue;
            }
            if !frustum.sees_sphere(cb.center, cb.radius) {
                continue;
            }
            if cb.center.distance_squared(camera.position) > BEND_LOD_DIST2 {
                draw_mesh(&cb.low);
            } else {
                draw_mesh(&cb.high);
            }
        }

        self.gates.vertices.clear();
        self.gates.indices.clear();
        for (idx, g) in c.gates.iter().enumerate() {
            if cutoff.is_some_and(|y| g.pos.y > y) {
                continue;
            }
            let height = if g.finish { 7. } else { 5. };
            let gcenter = g.pos + Vec3::Y * (height * 0.5);
            let gradius = 0.5 * (g.width * g.width + height * height).sqrt() + 1.;
            if !frustum.sees_sphere(gcenter, gradius) {
                continue;
            }
            let color = if g.finish || idx < r.cp {
                Color::from_hex(0x00d598)
            } else {
                SUN
            };
            let dir = forward(g.yaw);
            let across = Vec3::Y.cross(dir);
            for sign in [-1., 1.] {
                let p = g.pos + across * (sign * g.width / 2.);
                push_rbox(
                    &mut self.gates,
                    p + Vec3::Y * (height / 2.),
                    across,
                    dir,
                    vec3(0.28, height, 0.28),
                    color,
                );
                push_rbox(
                    &mut self.gates,
                    p + Vec3::Y * 0.35,
                    across,
                    dir,
                    vec3(0.6, 0.7, 0.6),
                    INK,
                );
            }
            push_rbox(
                &mut self.gates,
                g.pos + Vec3::Y * height,
                across,
                dir,
                vec3(g.width + 0.28, 0.35, 0.28),
                color,
            );
        }
        if !self.gates.indices.is_empty() {
            draw_mesh(&self.gates);
        }

        gl_use_default_material();

        if self.spectate && !preview {
            let eye = r.previous_eye.lerp(r.eye_pos(), alpha);
            let body_h = if r.eye < 1.3 { 0.72 } else { 1.12 };
            draw_cube(
                eye - Vec3::Y * (body_h * 0.5 + 0.18),
                vec3(0.46, body_h, 0.34),
                None,
                Color::from_hex(0x00d598),
            );
            draw_sphere(eye, 0.22, None, MINT);
        }

        // Translucent in-world erase horizon plane (reuses scratch mesh, 0 allocations).
        if let Some(y) = cutoff {
            let gap = y - camera.position.y;
            if gap > -20. && gap < 180. {
                let urgency = ((28. - gap.max(0.)) / 28.).clamp(0., 1.);
                let cx = camera.position.x;
                let cz = camera.position.z;
                let half = 220.;
                let base = vec3(cx - half, y, cz - half);
                let ex = Vec3::X * (half * 2.);
                let ez = Vec3::Z * (half * 2.);
                let r = 80.;
                let rb = vec3(cx - r, y, cz - r);
                let rx = Vec3::X * (r * 2.);
                let rz = Vec3::Z * (r * 2.);
                let band_h = Vec3::Y * 1.4;
                let sheet = Color::new(1., 0.34, 0.22, 0.06 + urgency * 0.14);
                let rim = Color::new(1., 0.48, 0.18, 0.38 + urgency * 0.38);
                self.gates.vertices.clear();
                self.gates.indices.clear();
                push_quad(&mut self.gates, base, ex, ez, sheet);
                push_quad(&mut self.gates, rb, rx, band_h, rim);
                push_quad(&mut self.gates, rb + rz, rx, band_h, rim);
                push_quad(&mut self.gates, rb, rz, band_h, rim);
                push_quad(&mut self.gates, rb + rx, rz, band_h, rim);
                draw_mesh(&self.gates);
            }
        }

        if !preview
            && profile.ghost
            && let Some(record) = profile.record(id)
        {
            let samples = &record.samples;
            let n = r.ticks as usize / 6;
            if let Some(pair) = samples.get(n..n + 2) {
                let a = Vec3::from_array(pair[0]);
                let b = Vec3::from_array(pair[1]);
                let p = a.lerp(b, (r.ticks % 6) as f32 / 6.);
                if p.distance(r.pos) > 1.
                    && a.distance(b) < 6.
                    && frustum.sees_sphere(p + Vec3::Y, 1.5)
                {
                    draw_cube(
                        p + Vec3::Y * 0.86,
                        vec3(0.48, 1.1, 0.36),
                        None,
                        Color::new(0., 0.8, 1., 0.55),
                    );
                    draw_sphere(p + Vec3::Y * 1.68, 0.23, None, MINT);
                }
            }
        }
        set_default_camera();
    }
}

fn player_camera(r: &Run, base_fov: f32, alpha: f32) -> Camera3D {
    // Interpolate physics only. Mouse aim stays current even above 120 fps.
    let pos = r.previous_eye.lerp(r.eye_pos(), alpha);
    let dir = forward(r.yaw) * r.pitch.cos() + Vec3::Y * r.pitch.sin();
    let boost = r.previous_fov + (r.fov_boost - r.previous_fov) * alpha;
    Camera3D {
        position: pos,
        target: pos + dir,
        up: Vec3::Y,
        fovy: (base_fov + boost).to_radians(),
        ..Default::default()
    }
}

#[test]
fn horizon_and_strafe_stay_aligned() {
    let mut r = Run::start();
    for pitch in [-1.48, -0.1, 0., 0.1, 1.48] {
        for yaw in [0., 1., 2., 3., 4., 5., 6.] {
            r.pitch = pitch;
            r.yaw = yaw;
            let cam = player_camera(&r, 78., 0.5);
            let right = (cam.target - cam.position).cross(cam.up).normalize();
            assert!(right.distance(forward(yaw).cross(Vec3::Y)) < 0.0001);
        }
    }
}

#[test]
fn armada_fits_macroquad_drawcall_limits() {
    let sectors = build_armada();
    assert!(!sectors.is_empty() && sectors.len() <= ARMADA_SECTORS);
    let (mut s_chunks, mut b_chunks, mut sv, mut si, mut bv, mut bi) = (0, 0, 0, 0, 0, 0);
    for sec in &sectors {
        assert!(sec.radius > 0.);
        for m in &sec.solid {
            assert!(m.vertices.len() <= ARMADA_CHUNK_VERTS);
            assert!(m.indices.len() <= ARMADA_CHUNK_INDICES);
            s_chunks += 1;
            sv += m.vertices.len();
            si += m.indices.len();
        }
        for m in &sec.beams {
            assert!(m.vertices.len() <= ARMADA_CHUNK_VERTS);
            assert!(m.indices.len() <= ARMADA_CHUNK_INDICES);
            b_chunks += 1;
            bv += m.vertices.len();
            bi += m.indices.len();
        }
    }
    println!(
        "armada sectors={} | solid={} chunks ({sv}v/{si}i), beams={} chunks ({bv}v/{bi}i)",
        sectors.len(),
        s_chunks,
        b_chunks
    );
}

fn time(ticks: u32) -> String {
    let ms = (ticks as u64 * 1000 + 60) / 120;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}
fn pb(p: &Profile, id: usize) -> String {
    match p.record(id).map_or(0, |r| r.ticks) {
        0 => "--:--.---".into(),
        t => time(t),
    }
}
fn scale() -> f32 {
    (screen_width() / 980.).min(screen_height() / 680.).min(1.6)
}
fn label(s: &str, x: f32, y: f32, size: f32, color: Color) {
    let k = scale();
    draw_text(s, x * k, y * k, size * k, color);
}
fn rect(x: f32, y: f32, w: f32, h: f32, color: Color) {
    let k = scale();
    draw_rectangle(x * k, y * k, w * k, h * k, color);
}
fn center(s: &str, y: f32, size: f32, color: Color) {
    let k = scale();
    let width = measure_text(s, None, (size * k) as u16, 1.).width;
    label(s, (screen_width() - width) / 2. / k, y, size, color);
}
fn button_h(text: &str, x: f32, y: f32, w: f32, h: f32, active: bool) -> bool {
    let over = Rect::new(x, y, w, h).contains(Vec2::from(mouse_position()) / scale());
    rect(
        x,
        y,
        w,
        h,
        if over {
            WHITE
        } else if active {
            MINT
        } else {
            Color::from_hex(0x203953)
        },
    );
    label(
        text,
        x + 14.,
        y + h * 0.64,
        20.,
        if over || active { INK } else { WHITE },
    );
    over && is_mouse_button_pressed(MouseButton::Left)
}
fn button(text: &str, x: f32, y: f32, w: f32, active: bool) -> bool {
    button_h(text, x, y, w, 44., active)
}
pub enum Action {
    Seed,
    Shuffle,
    Select(usize),
    Play,
    Next,
    Settings,
    Quit,
    Clear,
}
pub fn seed_entry(text: &str) {
    let mid = screen_height() / scale() / 2.;
    rect(0., mid - 110., screen_width() / scale(), 220., INK);
    center(
        "TRACK LAB   /   ENTER UP TO SIX DIGITS",
        mid - 48.,
        21.,
        MINT,
    );
    center(&format!("{text}_"), mid + 12., 46., WHITE);
    center("ENTER   Load track      ESC   Cancel", mid + 66., 20., ICE);
}
pub fn rec_badge(samples: usize) {
    let w = screen_width() / scale();
    let secs = samples as f32 / 40.;
    rect(w / 2. - 96., 84., 192., 28., INK);
    rect(w / 2. - 86., 93., 10., 10., DANGER);
    label(&format!("REC  {secs:>4.1}s  ({samples})"), w / 2. - 68., 104., 16., WHITE);
}
fn title(id: usize, p: &Profile) -> String {
    if id == LAB {
        format!("LAB  #{:06}", p.seed)
    } else {
        NAMES[id].into()
    }
}
pub fn menu(
    id: usize,
    r: &Run,
    p: &mut Profile,
    settings: bool,
    new_pb: bool,
    confirm: bool,
) -> Option<Action> {
    let h = screen_height() / scale();
    let y = (h - 680.) / 2.;
    rect(0., 0., 460., h, INK);
    rect(460., 0., 3., h, MINT);
    label("KINETIC", 36., y + 78., 66., WHITE);
    label(
        "P A R K O U R    /    T I M E   T R I A L",
        40.,
        y + 108.,
        17.,
        MINT,
    );
    if settings {
        label("SETTINGS", 40., y + 168., 30., WHITE);
        for (n, title) in [
            format!("Sensitivity    {:.2}x", p.sens),
            format!("Field of view    {:.0}", p.fov),
            format!("Render dist    {:.0}m", p.render_dist),
        ]
        .iter()
        .enumerate()
        {
            let row = y + 184. + n as f32 * 52.;
            label(title, 40., row + 29., 22., WHITE);
            for (j, key) in ["-", "+"].iter().enumerate() {
                if button(key, 322. + j as f32 * 52., row, 46., false) {
                    let sign = j as f32 * 2. - 1.;
                    match n {
                        0 => p.sens = (p.sens + 0.1 * sign).clamp(0.1, 3.),
                        1 => p.fov = (p.fov + 2. * sign).clamp(60., 104.),
                        _ => p.render_dist = (p.render_dist + 40. * sign).clamp(120., 600.),
                    }
                }
            }
        }
        for (n, (title, value)) in [
            ("PB ghost", &mut p.ghost),
            ("Key display", &mut p.keys),
            ("Audio", &mut p.audio),
        ]
        .into_iter()
        .enumerate()
        {
            if button(
                &format!("{title}   /   {}", if *value { "ON" } else { "OFF" }),
                40.,
                y + 346. + n as f32 * 50.,
                380.,
                false,
            ) {
                *value = !*value;
            }
        }
        if button(
            if confirm {
                "Click again to erase"
            } else {
                "Clear times and ghosts"
            },
            40.,
            y + 510.,
            380.,
            false,
        ) {
            return Some(Action::Clear);
        }
        if button("BACK", 40., y + 578., 380., true) {
            return Some(Action::Settings);
        }
        return None;
    }
    if r.finished {
        if id == SURVIVE {
            label(&title(id, p), 40., y + 178., 29., ICE);
            label(&time(r.ticks), 36., y + 250., 62., WHITE);
            label(
                if r.caught { "ERASED" } else { "VOID" },
                40.,
                y + 294.,
                32.,
                SUN,
            );
            if new_pb {
                label("NEW BEST SURVIVAL", 40., y + 330., 22., MINT);
            }
            label(
                &format!("Peak speed    {:.1} m/s", r.peak),
                40.,
                y + 390.,
                23.,
                WHITE,
            );
            label(
                &format!("Best time       {}", pb(p, id)),
                40.,
                y + 426.,
                23.,
                WHITE,
            );
            if button("RUN AGAIN    /    ENTER", 40., y + 492., 380., true) {
                return Some(Action::Play);
            }
            if button("COURSES", 40., y + 548., 380., false) {
                return Some(Action::Select(id));
            }
            return None;
        }
        let medal = TARGETS[id]
            .iter()
            .position(|t| r.ticks as f32 * DT <= *t)
            .unwrap_or(3);
        label(&title(id, p), 40., y + 178., 29., ICE);
        label(&time(r.ticks), 36., y + 250., 62., WHITE);
        label(
            ["GOLD", "SILVER", "BRONZE", "FINISHED"][medal],
            40.,
            y + 294.,
            32.,
            SUN,
        );
        if new_pb {
            label("NEW PERSONAL BEST", 40., y + 330., 22., MINT);
        }
        label(
            &format!("Peak speed    {:.1} m/s", r.peak),
            40.,
            y + 390.,
            23.,
            WHITE,
        );
        label(
            &format!("Best time       {}", pb(p, id)),
            40.,
            y + 426.,
            23.,
            WHITE,
        );
        if button(
            if id == LAB {
                "NEW SEED    /    ENTER"
            } else {
                "NEXT COURSE    /    ENTER"
            },
            40.,
            y + 492.,
            380.,
            true,
        ) {
            return Some(Action::Next);
        }
        if button("RETRY   /   R", 40., y + 548., 184., false) {
            return Some(Action::Play);
        }
        if button("COURSES", 236., y + 548., 184., false) {
            return Some(Action::Select(id));
        }
        return None;
    }
    label("COURSES    /    1 - 9, 0, V", 40., y + 138., 18., ICE);
    label("BEST TIME", 319., y + 138., 18., ICE);
    for (n, name) in NAMES.iter().enumerate() {
        let row = y + 144. + 35. * n as f32;
        if button_h(
            &format!("{:02}     {}", n + 1, name),
            40.,
            row,
            380.,
            33.,
            id == n,
        ) {
            return Some(Action::Select(n));
        }
        label(
            &pb(p, n),
            308.,
            row + 22.,
            17.,
            if id == n
                || Rect::new(40., row, 380., 33.).contains(Vec2::from(mouse_position()) / scale())
            {
                INK
            } else {
                ICE
            },
        );
    }
    let panel = (screen_width() / scale() - 464.).max(480.);
    rect(panel, y + 430., 432., 226., INK);
    label(&title(id, p), panel + 20., y + 470., 29., WHITE);
    if id == SURVIVE {
        label(
            "ENDLESS   /   Outrun the erase",
            panel + 20.,
            y + 506.,
            20.,
            MINT,
        );
        label(
            "The erase sweeps down from above.",
            panel + 20.,
            y + 538.,
            18.,
            WHITE,
        );
        label(
            "Track pieces vanish as it reaches them.",
            panel + 20.,
            y + 564.,
            18.,
            WHITE,
        );
        label(
            &format!("Best survival   {}", pb(p, id)),
            panel + 20.,
            y + 596.,
            19.,
            SUN,
        );
        label(
            "Wall gliding keeps your speed up.",
            panel + 20.,
            y + 626.,
            17.,
            MINT,
        );
    } else {
        let [g, s, b] = TARGETS[id];
        label(
            &format!("Gold {g}s     Silver {s}s     Bronze {b}s"),
            panel + 20.,
            y + 504.,
            19.,
            SUN,
        );
    }
    if id == LAB {
        label(
            "EXPERIMENTAL   /   Generated tracks",
            panel + 20.,
            y + 542.,
            20.,
            MINT,
        );
        label(
            "Retry the same seed with R.",
            panel + 20.,
            y + 570.,
            19.,
            ICE,
        );
        if button("SHUFFLE  /  N", panel + 20., y + 590., 186., false) {
            return Some(Action::Shuffle);
        }
        if button("ENTER SEED", panel + 218., y + 590., 194., false) {
            return Some(Action::Seed);
        }
    } else if id != SURVIVE {
        label(
            "WASD   Move      SPACE   Hold to jump",
            panel + 20.,
            y + 532.,
            18.,
            WHITE,
        );
        label(
            "SHIFT   Slide      R   Retry      ESC   Pause",
            panel + 20.,
            y + 557.,
            18.,
            WHITE,
        );
        label(
            "Hold SHIFT on a wall to WALL GLIDE; look up/down to climb/dive.",
            panel + 20.,
            y + 584.,
            16.,
            MINT,
        );
        label(
            "SPACE kicks off; release SHIFT to drop.",
            panel + 20.,
            y + 609.,
            18.,
            MINT,
        );
        label(
            "Air: release W, hold A/D and turn to SYNC.",
            panel + 20.,
            y + 634.,
            18.,
            MINT,
        );
    }
    if button(
        if r.ticks > 0 {
            "RESUME    /    ENTER"
        } else {
            "PLAY    /    ENTER"
        },
        40.,
        y + 556.,
        380.,
        true,
    ) {
        return Some(Action::Play);
    }
    if button("SETTINGS", 40., y + 612., 240., false) {
        return Some(Action::Settings);
    }
    if button("QUIT", 292., y + 612., 128., false) {
        return Some(Action::Quit);
    }
    None
}

pub fn hud(id: usize, r: &Run, p: &Profile, c: &Course, i: Input) {
    let intensity = ((r.velocity.length() - 18.) / 22.).clamp(0., 1.);
    if intensity > 0. {
        let mid = vec2(screen_width(), screen_height()) * 0.5;
        for n in 0..22 {
            let ray = Vec2::from_angle(n as f32 * 2.4) * mid * 1.35;
            let t = (n as f32 * 0.73 + r.ticks as f32 * DT * 4.).fract();
            let a = mid + ray * (0.6 + 0.28 * t);
            let b = a + ray * 0.22;
            draw_line(
                a.x,
                a.y,
                b.x,
                b.y,
                1.6,
                Color::new(
                    1.,
                    1.,
                    1.,
                    intensity * 0.24 * (t * std::f32::consts::PI).sin(),
                ),
            );
        }
    }
    let w = screen_width() / scale();
    let h = screen_height() / scale();
    rect(20., 20., 220., 74., INK);
    label(&title(id, p), 36., 50., 24., WHITE);
    label(
        &format!(
            "{}   {}",
            if id == SURVIVE { "BEST" } else { "PB" },
            pb(p, id)
        ),
        36.,
        78.,
        20.,
        MINT,
    );
    rect(w / 2. - 116., 20., 232., 58., INK);
    center(&time(r.ticks), 61., 40., WHITE);
    if id == SURVIVE {
        let t = r.ticks as f32 * DT;
        let ref_y = r
            .ground
            .and_then(|idx| c.decks.get(idx))
            .map_or(r.pos.y, |d| deck_anchor_y(*d));
        let gap = (c.erase_y(t) - ref_y).max(0.);
        let eta = c.erase_eta(t, ref_y);
        let urgency = (1. - eta / 8.).clamp(0., 1.);
        let danger_col = if eta < 2. {
            DANGER
        } else if eta < 5. {
            SUN
        } else {
            MINT
        };
        let eta_text = if eta <= 0.01 {
            "ETA   NOW!".to_string()
        } else if eta > 99. {
            "ETA   99+s".to_string()
        } else {
            format!("ETA  {eta:>4.1}s")
        };
        let panic = ((3.5 - eta) / 3.5).clamp(0., 1.);
        if panic > 0. {
            let pulse = 0.72 + 0.28 * (t * (5. + panic * 7.)).sin();
            let edge = (14. + panic * 26.) * scale();
            let sw = screen_width();
            let sh = screen_height();
            let ec = Color::new(1., 0.28, 0.24, panic * panic * 0.26 * pulse);
            draw_rectangle(0., 0., sw, edge, ec);
            draw_rectangle(0., sh - edge, sw, edge, ec);
            draw_rectangle(0., edge, edge, sh - edge * 2., ec);
            draw_rectangle(sw - edge, edge, edge, sh - edge * 2., ec);
        }
        rect(w - 246., 20., 226., 112., INK);
        label(&format!("GAP  {gap:>4.1}m"), w - 230., 48., 22., danger_col);
        label(&eta_text, w - 230., 76., 22., danger_col);
        label(
            &format!("ERASE  {:.1} m/s", c.purge_speed(t)),
            w - 230.,
            100.,
            16.,
            ICE,
        );
        rect(w - 230., 112., 194., 9., Color::from_hex(0x30445a));
        let bar_col = if eta < 2.5 && ((t * 8.).sin() > 0.) {
            WHITE
        } else {
            danger_col
        };
        rect(w - 230., 112., 194. * urgency, 9., bar_col);
        if r.ground.is_none() && !r.wall_glide {
            let fall_limit = c.void.max(r.track_depth - SURVIVE_FALL_DEPTH);
            let void_gap = (r.pos.y - fall_limit).max(0.);
            if void_gap < SURVIVE_FALL_DEPTH - 18. {
                rect(w - 246., 140., 226., 34., INK);
                label(
                    &format!("VOID  {void_gap:>4.0}m"),
                    w - 230.,
                    163.,
                    19.,
                    if void_gap < 30. { DANGER } else { SUN },
                );
            }
        }
    } else {
        rect(w - 193., 20., 173., 58., INK);
        label(
            &format!("CP   {} / {}", r.cp, c.gates.len() - 1),
            w - 166.,
            58.,
            24.,
            SUN,
        );
    }
    if r.ticks == 0 {
        center("MOVE TO START", 121., 22., INK);
    }
    if r.toast > 0. {
        rect(w / 2. - 145., h * 0.29 - 30., 290., 42., INK);
        center(r.message, h * 0.29, 26., SUN);
    }
    draw_circle(screen_width() / 2., screen_height() / 2., 4., INK);
    draw_circle(screen_width() / 2., screen_height() / 2., 2., WHITE);
    let cutoff = c.survival.then(|| c.erase_y(r.ticks as f32 * DT));
    if let Some(d) = c
        .decks
        .iter()
        .filter(|d| {
            if cutoff.is_some_and(|y| deck_anchor_y(**d) > y) {
                return false;
            }
            let (x, z) = d.local(r.pos);
            d.grade > 0. && d.contains(x, z) && r.pos.y >= d.height(z) - 0.02
        })
        .min_by(|a, b| {
            let da = r.pos.y - a.height(a.local(r.pos).1);
            let db = r.pos.y - b.height(b.local(r.pos).1);
            da.total_cmp(&db)
        })
    {
        rect(w / 2. - 54., h / 2. + 18., 108., 9., INK);
        rect(w / 2. - 52., h / 2. + 20., 104. * r.align(*d), 5., MINT);
    }
    rect(w / 2. - 100., h - 88., 200., 62., INK);
    if r.wall_glide {
        rect(w / 2. - 100., h - 124., 200., 30., SUN);
        label("WALL GLIDE", w / 2. - 62., h - 103., 20., INK);
    } else if r.ground.is_none() && i.movement.y < 0. && r.velocity.length() > 1. {
        rect(w / 2. - 100., h - 124., 200., 30., ICE);
        label("DIVE", w / 2. - 24., h - 103., 20., INK);
    } else if r.ground.is_none() && i.movement.x != 0. {
        rect(w / 2. - 100., h - 117., 200., 29., INK);
        label("SYNC", w / 2. - 90., h - 96., 17., ICE);
        rect(w / 2. - 34., h - 107., 122., 9., Color::from_hex(0x30445a));
        rect(
            w / 2. - 34.,
            h - 107.,
            122. * r.air_sync,
            9.,
            if r.air_sync > 0.8 { SUN } else { MINT },
        );
    }
    center(
        &format!("{:.1} m/s", r.velocity.length()),
        h - 47.,
        36.,
        MINT,
    );
    if p.keys {
        for (n, (key, on)) in [
            ("A", i.movement.x < 0.),
            ("W", i.movement.y > 0.),
            ("S", i.movement.y < 0.),
            ("D", i.movement.x > 0.),
            ("SHIFT", i.slide),
            ("SPACE", i.held),
        ]
        .iter()
        .enumerate()
        {
            let x = 20. + n as f32 * 38. + if n == 5 { 37. } else { 0. };
            rect(
                x,
                h - 60.,
                if n < 4 { 34. } else { 71. },
                34.,
                if *on { MINT } else { INK },
            );
            label(key, x + 10., h - 37., 18., if *on { INK } else { WHITE });
        }
    }
}
