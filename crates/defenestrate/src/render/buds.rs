//! The ear buds in their case.

use super::mesh::{Colour, Mesh, rgb};
use defenestrate_world::lens::Pose;
use glam::{Vec2, Vec3, vec2};

const TEAL: Colour = rgb(0x4f8576);
const RIM: Colour = rgb(0x6ba292);
const LID: Colour = rgb(0x3f7264);
const LINING: Colour = rgb(0x33302c);
const HOLLOW: Colour = rgb(0x14110f);
const SHELL: Colour = rgb(0xfbf0dc);
const STEM: Colour = rgb(0xe9dcc0);
const TIP: Colour = rgb(0x4a3324);
/// Its light, with the buds in it and without.
const CHARGED: Colour = rgb(0x8fd694);
const EMPTY: Colour = rgb(0xf4a03c);

/// How far to either side of the middle each bud is.
const APART: f32 = 0.026;

/// A slab from `z[0]` to `z[1]`, with its corners cut off by `cut`: first those at
/// the top, then those at the bottom.
fn slab(m: &mut Mesh, pose: &Pose, (a, b): (Vec2, Vec2), cut: [f32; 2], z: [f32; 2], c: Colour) {
    let [top, bottom] = cut;
    let edge = [
        vec2(a.x + bottom, a.y),
        vec2(b.x - bottom, a.y),
        vec2(b.x, a.y + bottom),
        vec2(b.x, b.y - top),
        vec2(b.x - top, b.y),
        vec2(a.x + top, b.y),
        vec2(a.x, b.y - top),
        vec2(a.x, a.y + bottom),
    ];
    let [near, far] = z.map(|z| edge.map(|p| pose.point(p.extend(z))));
    for i in 0..edge.len() {
        let next = (i + 1) % edge.len();
        // Lighter where it faces up.
        let along = (edge[next] - edge[i]).normalize_or_zero();
        let light = 0.88 - 0.2 * along.x;
        let side = [near[i], near[next], far[next], far[i]];
        m.polygon(&side, Vec3::Y, c.lit(light));
    }
    m.polygon(&far, Vec3::Y, c.lit(0.8));
    m.polygon(&near, Vec3::Y, c);
}

/// The open case, its middle at the pose's. If you wear the buds it is empty.
pub fn case(m: &mut Mesh, pose: &Pose, worn: bool) {
    let point = |own| pose.point(own);
    // The lid stands up at the back.
    let lid = (vec2(-0.06, -0.004), vec2(0.06, 0.0575));
    slab(m, pose, lid, [0.012, 0.0], [0.027, 0.0385], LID);
    let inside = (vec2(-0.051, 0.0), vec2(0.051, 0.05));
    slab(m, pose, inside, [0.009, 0.0], [0.026, 0.0275], LINING);
    let body = (vec2(-0.06, -0.0575), vec2(0.06, -0.01));
    slab(m, pose, body, [0.0, 0.012], [-0.0365, 0.0385], TEAL);
    let mut block = |from: [f32; 3], to: [f32; 3], colour| {
        m.held_block(&point, from.into(), to.into(), colour);
    };
    block([-0.06, -0.01, -0.0365], [0.06, -0.004, 0.0385], RIM);
    block([-0.052, -0.004, -0.029], [0.052, -0.003, 0.026], LINING);
    let light = if worn { EMPTY } else { CHARGED };
    block([-0.0055, -0.036, -0.038], [0.0055, -0.025, -0.0365], light);
    for x in [-APART, APART] {
        block(
            [x - 0.016, -0.003, -0.02],
            [x + 0.016, -0.0025, 0.016],
            HOLLOW,
        );
        if worn {
            continue;
        }
        block(
            [x - 0.0045, -0.003, -0.005],
            [x + 0.0045, 0.018, 0.004],
            STEM,
        );
        block([x - 0.011, 0.015, -0.009], [x + 0.011, 0.034, 0.008], SHELL);
        block([x - 0.0055, 0.019, -0.013], [x + 0.0055, 0.03, -0.009], TIP);
    }
}
