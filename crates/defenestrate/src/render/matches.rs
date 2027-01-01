//! Matches and what they light: the box, a match in your hand, the candle on the
//! dresser, the trash on fire with its smoke, and the smoke alarm.
//!
//! Flames shine by themselves and hide what is behind them. What they light up is
//! see-through, and only ever on walls, floors and ceilings: never on anything to read.

use super::{
    cozy::{CREAM, INK},
    mesh::{Colour, Mesh, rgb},
    trash::random,
};
use defenestrate_world::{
    camera::Camera,
    lens::{Pose, Stand},
    matches::{ALARM, BOX, Fire, Match, STICK},
    room::HEIGHT,
};
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::TAU;

const SLEEVE: Colour = rgb(0xc4523a);
const STRIKER: Colour = rgb(0x5b4334);
const TRAY: Colour = rgb(0xe2c583);
const WOOD: Colour = rgb(0xe6c48f);
const HEAD: Colour = rgb(0xa63d2f);
const COAL: Colour = rgb(0x33261f);
const SPARK: Colour = rgb(0xffc65a);

const ORANGE: Colour = rgb(0xf08a32);
const YELLOW: Colour = rgb(0xffc65a);
const WHITE: Colour = rgb(0xfff3c4);

const POT: Colour = rgb(0xb4654a);
const POT_RIM: Colour = rgb(0xc77a5c);
const SOIL: Colour = rgb(0x5b4334);
const CACTUS: Colour = rgb(0x5fac6b);
/// Lit from within, which you see at night.
const AGLOW: Colour = rgb(0x7fcb7c);
const WICK: Colour = rgb(0x2b2320);
const CANDLELIGHT: u32 = 0xffb860;
const FIRELIGHT: u32 = 0xffa04a;
const SHADE: Colour = Colour(0x3c1e0f, 0.25);
const SMOKE: u32 = 0xe9e4dc;

/// Flames jump this often in a second.
const JUMPS: f32 = 12.0;
/// And the candle's, which is out of the wind.
const QUIVERS: f32 = 7.0;

/// How you look at a flame, which is flat and turns to you.
struct Eye {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
}

impl Eye {
    fn new(camera: &Camera) -> Eye {
        let (sin, cos) = camera.yaw.sin_cos();
        let (right, ahead) = (vec3(cos, 0.0, sin), camera.forward());
        Eye {
            at: camera.at,
            right,
            up: right.cross(ahead),
            ahead,
        }
    }

    /// One tongue of fire, its tip this far aside and all of it this much nearer.
    fn tongue(&self, m: &mut Mesh, foot: Vec3, size: Vec2, aside: f32, near: f32, c: Colour) {
        let corners = [
            (-0.28, 0.0, 0.0),
            (0.28, 0.0, 0.0),
            (0.5, 0.26, 0.1),
            (0.3, 0.6, 0.45),
            (0.0, 1.0, 1.0),
            (-0.26, 0.55, 0.4),
            (-0.5, 0.24, 0.1),
        ];
        let corners = corners.map(|(x, y, bent)| {
            let across = self.right * (x * size.x + bent * aside);
            foot - self.ahead * near + across + Vec3::Y * y * size.y
        });
        m.polygon(&corners, Vec3::Y, c);
    }

    /// A small flame: orange, yellow and almost white inside.
    fn flame(&self, m: &mut Mesh, foot: Vec3, high: f32, aside: f32) {
        for (share, wide, up, near, colour) in [
            (1.0, 0.46, 0.0, 0.0, ORANGE),
            (0.68, 0.3, 0.04, 0.06, YELLOW),
            (0.38, 0.17, 0.06, 0.12, WHITE),
        ] {
            let foot = foot + Vec3::Y * high * up;
            let size = vec2(wide, share) * high;
            self.tongue(m, foot, size, aside * share, near * high, colour);
        }
    }

    /// A thin curl of smoke, this high.
    fn wisp(&self, m: &mut Mesh, foot: Vec3, high: f32, time: f32, thick: f32) {
        const STEPS: usize = 9;
        let sides: Vec<[Vec3; 2]> = (0..=STEPS)
            .map(|step| {
                let t = step as f32 / STEPS as f32;
                let curl = (t * 6.5 - time * 1.3).sin() * (0.05 + 0.2 * t) * 0.4;
                let wide = 0.045 * (TAU / 2.0 * (0.12 + 0.86 * t)).sin();
                let up = foot + Vec3::Y * t * high;
                [-wide, wide].map(|side| up + self.right * (curl + side) * high)
            })
            .collect();
        for pair in sides.windows(2) {
            let ([a, b], [c, d]) = (pair[0], pair[1]);
            m.polygon(&[a, b, d, c], Vec3::Y, Colour(SMOKE, thick));
        }
    }

    /// A round puff of it. No two have the same shape.
    fn puff(&self, m: &mut Mesh, at: Vec3, radius: f32, thick: f32, id: u32) {
        let corners: [Vec3; 8] = std::array::from_fn(|i| {
            let way = Vec2::from_angle(i as f32 / 8.0 * TAU + id as f32);
            let out = radius * (0.85 + 0.3 * random(id * 9 + i as u32));
            at + (self.right * way.x + self.up * way.y) * out
        });
        let grey = rgb(0x8d8781).towards(rgb(0xbdb6ac), random(id));
        m.polygon(&corners, Vec3::Y, Colour(grey.0, thick));
    }
}

/// Part of something round and upright, in terms of its own that `point` places: up to
/// this height and radius from that one.
fn round(
    m: &mut Mesh,
    point: impl Fn(Vec3) -> Vec3,
    [low, wide]: [f32; 2],
    [high, narrow]: [f32; 2],
    sides: usize,
    colour: Colour,
) {
    let at = |i: usize, radius: f32, y: f32| {
        let way = Vec2::from_angle(i as f32 / sides as f32 * TAU) * radius;
        point(vec3(way.x, y, way.y))
    };
    for i in 0..sides {
        let way = Vec2::from_angle((i as f32 + 0.5) / sides as f32 * TAU);
        // The room's light is too even to tell its sides apart.
        let light = 0.95 + 0.08 * (way.y * 0.3 - way.x * 0.7);
        let corners = [
            at(i, wide, low),
            at(i + 1, wide, low),
            at(i + 1, narrow, high),
            at(i, narrow, high),
        ];
        m.polygon(&corners, Vec3::Y, colour.lit(light));
    }
}

fn disc(m: &mut Mesh, point: impl Fn(Vec3) -> Vec3, y: f32, radius: f32, colour: Colour) {
    let corners: [Vec3; 16] = std::array::from_fn(|i| {
        let way = Vec2::from_angle(i as f32 / 16.0 * TAU) * radius;
        point(vec3(way.x, y, way.y))
    });
    m.polygon(&corners, Vec3::Y, colour);
}

/// The matchbox, its label up.
pub fn matchbox(m: &mut Mesh, pose: &Pose) {
    let point = |own| pose.point(own);
    let Vec3 { x, y, z } = BOX / 2.0;
    m.held_block(&point, vec3(-x, -y, -z), vec3(x, y, z), SLEEVE);
    for side in [-1.0, 1.0] {
        let (near, far) = (side * z, side * (z + 0.0008));
        let low = vec3(0.004 - x, 0.005 - y, near.min(far));
        let high = vec3(x - 0.004, y - 0.005, near.max(far));
        m.held_block(&point, low, high, STRIKER);
        let (near, far) = (side * x, side * (x + 0.001));
        let low = vec3(near.min(far), 0.004 - y, 0.004 - z);
        let high = vec3(near.max(far), y - 0.004, z - 0.004);
        m.held_block(&point, low, high, TRAY);
    }
    // The label has a flame on it, and something written to both sides.
    let mut flat = |corners: &[[f32; 2]], above: f32, colour| {
        let up = y + 0.0008 + above;
        let corners = corners.iter().map(|[a, b]| point(vec3(*a, up, -b)));
        m.polygon(&corners.collect::<Vec<_>>(), Vec3::Y, colour);
    };
    let square = |a: [f32; 2], b: [f32; 2]| [a, [b[0], a[1]], b, [a[0], b[1]]];
    flat(&square([-0.05, -0.029], [0.05, 0.029]), 0.0, CREAM);
    let flame = [
        [-0.011, 0.017],
        [0.011, 0.017],
        [0.016, 0.004],
        [0.007, -0.009],
        [0.001, -0.023],
        [-0.008, -0.007],
        [-0.016, 0.005],
    ];
    flat(&flame, 0.0006, ORANGE);
    let inner = [
        [-0.005, 0.016],
        [0.005, 0.016],
        [0.007, 0.006],
        [0.0, -0.008],
        [-0.007, 0.006],
    ];
    flat(&inner, 0.0012, rgb(0xffe58a));
    for side in [-1.0, 1.0] {
        for line in [-0.016, 0.016] {
            let (a, b) = (side * 0.026, side * 0.042);
            flat(&square([a, line - 0.002], [b, line + 0.002]), 0.0006, INK);
        }
    }
}

/// What it throws on the nightstand.
pub fn shadow(m: &mut Mesh, stand: &Stand) {
    let size = stand.high - stand.low;
    let foot = stand.middle().with_y(stand.low.y + 0.0005);
    m.floor_ellipse(foot, vec2(size.x, size.z) * 0.58, SHADE);
}

/// A match in your hand. Its flame goes to what `shines`.
pub fn held(m: &mut Mesh, shines: &mut Mesh, camera: &Camera, pose: &Pose, lit: &Match, time: f32) {
    const THIN: f32 = 0.0021;
    let eye = Eye::new(camera);
    let point = |own| pose.point(own);
    let burnt = STICK * (1.0 - lit.burnt());
    let thin = vec3(THIN, 0.0, THIN);
    m.held_block(&point, -thin, thin + Vec3::Y * burnt, WOOD);
    if burnt < STICK {
        let (a, b) = (Vec3::Y * burnt - thin, Vec3::Y * STICK + thin);
        m.held_block(&point, a, b, COAL);
    }
    let head = Vec3::Y * STICK;
    let colour = if lit.lit() { WICK } else { HEAD };
    let tip = head + Vec3::Y * 0.011;
    m.held_block(&point, head - thin * 1.9, tip + thin * 1.9, colour);

    let scale = pose.up.length();
    if !lit.lit() {
        for i in 0..6 {
            let off = vec2(random(i) - 0.2, random(i + 7) - 0.5) * vec2(0.03, 0.025);
            let at = point(head) + (eye.right * off.x + eye.up * off.y) * scale;
            eye.tongue(shines, at, Vec2::splat(0.005) * scale, 0.0, 0.0, SPARK);
        }
    }
    let high = 0.044 * lit.flame();
    if high > 0.001 {
        let high = high * scale * quiver(time, 0);
        eye.flame(shines, point(lit.at()), high, high * lean(time, 0));
    }
}

/// How much higher or lower a small flame is right now, and how far it leans.
fn quiver(time: f32, id: u32) -> f32 {
    0.9 + 0.2 * between(time * QUIVERS, id)
}

fn lean(time: f32, id: u32) -> f32 {
    0.3 * (between(time * QUIVERS * 0.6, id + 50) - 0.3)
}

/// From one random number to the next as `beat` goes on, without a jump.
fn between(beat: f32, id: u32) -> f32 {
    let (at, t) = (beat.floor(), beat.fract());
    let roll = |beat: f32| random((beat as u32).wrapping_mul(7).wrapping_add(id * 131));
    roll(at) + (roll(at + 1.0) - roll(at)) * t
}

/// A match on its way into the can, or flaring up in there.
pub fn loose(shines: &mut Mesh, camera: &Camera, at: Vec3, high: f32, time: f32) {
    let eye = Eye::new(camera);
    eye.flame(shines, at, high, high * lean(time, 1));
}

/// The smoke of something small that has just gone out. `t` runs from 0 to 1.
pub fn went_out(steam: &mut Mesh, camera: &Camera, at: Vec3, high: f32, t: f32) {
    let up = high * (0.3 + 0.7 * (t * 3.0).min(1.0));
    let thick = 0.5 * (1.0 - t) * (t * 12.0).min(1.0);
    Eye::new(camera).wisp(steam, at, up, t * 3.0, thick);
}

/// A candle that looks like a cactus, or a cactus that looks like a candle.
pub struct Candle<'a> {
    pub stand: &'a Stand,
    pub lit: bool,
    /// How far night has fallen.
    pub night: f32,
    /// How long its flame has flickered.
    pub time: f32,
}

/// Where its wick is, above its foot.
const WICK_AT: f32 = 0.129;

impl Candle<'_> {
    fn foot(&self) -> Vec3 {
        self.stand.middle().with_y(self.stand.low.y)
    }

    pub fn wick(&self) -> Vec3 {
        self.foot() + Vec3::Y * (WICK_AT + 0.014)
    }

    /// What shines goes to `shines`, and that is most of it at night.
    pub fn draw(&self, m: &mut Mesh, shines: &mut Mesh, camera: &Camera) {
        let foot = self.foot();
        let point = |own: Vec3| foot + own;
        m.floor_ellipse(foot + Vec3::Y * 0.002, Vec2::splat(0.05), SHADE);
        round(m, point, [0.0, 0.03], [0.042, 0.039], 12, POT);
        round(m, point, [0.042, 0.043], [0.054, 0.043], 12, POT_RIM);
        disc(m, point, 0.054, 0.043, SOIL);
        m.block(
            foot + vec3(-0.0015, WICK_AT, -0.0015),
            foot + vec3(0.0015, WICK_AT + 0.014, 0.0015),
            WICK,
        );
        let within = self.lit && self.night > 0.5;
        {
            let m = if within { &mut *shines } else { &mut *m };
            let green = if within { AGLOW } else { CACTUS };
            round(m, point, [0.05, 0.021], [0.085, 0.026], 9, green);
            round(m, point, [0.085, 0.026], [0.12, 0.022], 9, green);
            round(m, point, [0.12, 0.022], [0.13, 0.01], 9, green.lit(1.1));
            disc(m, point, 0.13, 0.01, rgb(0xd8efb0));
            for (side, y) in [(-1.0, 0.078), (1.0, 0.092)] {
                let mut arm = |from: f32, to: f32, high: f32, colour| {
                    let (a, b) = (side * from, side * to);
                    m.block(
                        foot + vec3(-0.008, y, a.min(b)),
                        foot + vec3(0.008, y + high, a.max(b)),
                        colour,
                    );
                };
                arm(0.02, 0.045, 0.014, green.lit(0.93));
                arm(0.036, 0.05, 0.036, green);
            }
        }
        // Its spines, towards the room.
        for i in 0..12 {
            let way = Vec2::from_angle(((i % 4) as f32 - 1.5) * 0.5) * 0.0265;
            let at = foot + vec3(way.x, 0.066 + (i / 4) as f32 * 0.02, way.y);
            m.block(
                at - vec3(0.001, 0.0, 0.001),
                at + vec3(0.002, 0.005, 0.001),
                CREAM,
            );
        }
        if self.lit {
            let high = 0.05 * quiver(self.time, 2);
            let at = foot + Vec3::Y * (WICK_AT + 0.009);
            let aside = high * lean(self.time, 2);
            Eye::new(camera).flame(shines, at, high, aside);
        }
    }

    /// The warm pool on the dresser that `top` is, and on the wall behind it.
    pub fn glow(&self, m: &mut Mesh, [from, to]: [Vec2; 2]) {
        if !self.lit || self.night <= 0.0 {
            return;
        }
        let strong = self.night * (0.92 + 0.08 * between(self.time * QUIVERS, 2));
        let foot = self.foot();
        for i in 0..6 {
            let size = 1.0 - i as f32 * 0.15;
            let up = i as f32 * 0.0005;
            let wall = ring(vec2(0.68, 0.62) * size).map(|p| {
                // Not on the side of the dresser.
                let y = (foot.y + 0.218 + p.y).max(foot.y + 0.02);
                vec3(from.x + 0.04 + up * 2.4, y, foot.z + p.x)
            });
            m.polygon(&wall, Vec3::X, Colour(CANDLELIGHT, 0.075 * strong));
            let pool = ring(vec2(0.42, 0.5) * size).map(|p| {
                let at = (vec2(foot.x, foot.z) + p).clamp(from, to);
                vec3(at.x, foot.y + 0.003 + up, at.y)
            });
            m.polygon(&pool, Vec3::Y, Colour(CANDLELIGHT, 0.09 * strong));
        }
    }
}

fn ring(radii: Vec2) -> [Vec2; 28] {
    std::array::from_fn(|i| Vec2::from_angle(i as f32 / 28.0 * TAU) * radii)
}

/// How much of firelight you see by day.
const BY_DAY: f32 = 0.34;

/// The flames over a can that is open at `top`, and what they light up.
pub fn fire(m: &mut Mesh, shines: &mut Mesh, camera: &Camera, top: Vec3, fire: &Fire, night: f32) {
    let (power, time, high) = (fire.power(), fire.time(), fire.high());
    if power < 0.01 {
        return;
    }
    let eye = Eye::new(camera);
    let beat = (time * JUMPS) as u32;
    for i in 0..11 {
        let way = Vec2::from_angle(i as f32 * 2.4 + 0.3);
        let out = 0.11 * ((i as f32 + 0.5) / 11.0).sqrt();
        let foot = top + vec3(way.x * out, -0.045, way.y * out);
        let tall = (0.35 + 0.65 * (1.0 - out / 0.2)) * (0.62 + 0.38 * random(i * 17 + beat));
        let tall = (0.14 + high * tall) * power;
        let aside = (random(i * 5 + beat * 3) - 0.5) * 0.14;
        let red = rgb([0xdf5026, 0xe8642c][i as usize % 2]);
        let mut tongue = |wide, share, near, colour| {
            let size = vec2(wide, tall * share);
            eye.tongue(shines, foot, size, aside * share, near, colour);
        };
        tongue(0.17, 1.0, 0.0, red);
        tongue(0.12, 0.72, 0.03, rgb(0xf6a13a));
        if i < 7 {
            tongue(0.075, 0.44, 0.05, rgb(0xffe58a));
        }
    }
    // Sparks.
    for i in 0..9 {
        let life = (time * 0.9 + random(i)).fract();
        if life * power > 0.1 {
            let off = vec2(random(i + 9), random(i + 20)) - 0.5;
            let side = off.x * 0.3 + (time * 3.0 + i as f32).sin() * 0.05;
            let at = top + vec3(side, 0.02 + life * (high + 0.5), off.y * 0.3);
            eye.tongue(shines, at, Vec2::splat(0.018), 0.0, 0.0, rgb(0xffb25a));
        }
    }

    let much = BY_DAY + (1.0 - BY_DAY) * night;
    let strong = power * (0.85 + 0.15 * random(beat)) * much * (0.7 + 0.35 * high);
    let glow = |share: f32| Colour(FIRELIGHT, share * strong);
    // Up to the wall, and below the window in it.
    const WALL: f32 = 4.965;
    for i in 0..4 {
        let (size, up) = (1.0 - i as f32 * 0.22, i as f32 * 0.002);
        let floor = ring(vec2(1.5, 1.25) * size)
            .map(|p| vec3((top.x - 0.23 + p.x).min(WALL), 0.019 + up, top.z + p.y));
        m.polygon(&floor, Vec3::Y, glow(0.18));
        let wall = ring(vec2(1.2, 0.9) * size).map(|p| {
            let y = (0.5 + p.y).clamp(0.14, 0.655);
            vec3(WALL - up, y, top.z + p.x)
        });
        m.polygon(&wall, Vec3::NEG_X, glow(0.16));
        let ceiling = ring(vec2(0.8, 0.75) * size)
            .map(|p| vec3(top.x - 0.53 + p.x, HEIGHT - 0.004 - up, top.z + 0.3 + p.y));
        m.polygon(&ceiling, Vec3::NEG_Y, glow(0.1));
    }
}

/// Its smoke, up to the ceiling and along that to the alarm. The farthest first, as it is
/// see-through.
pub fn smoke(steam: &mut Mesh, camera: &Camera, top: Vec3, fire: &Fire) {
    const PUFFS: u32 = 26;
    let eye = Eye::new(camera);
    let (thick, time) = (fire.smoke(), fire.time());
    if thick > 0.01 {
        let low = top.y + 0.17 + fire.high() * fire.power() * 0.8;
        let mut puffs: Vec<(Vec3, f32, u32)> = (0..PUFFS)
            .map(|i| {
                let life = (time * 0.28 + i as f32 / PUFFS as f32).fract();
                let rise = (life * 1.5).min(1.0);
                let spread = (life - 0.66).max(0.0) * 2.2;
                let x = (random(i + 60) - 0.5) * 0.16 - 0.55 * rise;
                let x = x - spread * (0.4 + random(i));
                let z = 0.3 * rise + spread * (random(i + 4) - 0.3);
                let y = low + (HEIGHT - 0.18 - low) * rise;
                (vec3(top.x + x, y, top.z + z), life, i)
            })
            .collect();
        let far = |at: Vec3| at.distance_squared(eye.at);
        puffs.sort_by(|a, b| far(b.0).total_cmp(&far(a.0)));
        for (at, life, i) in puffs {
            let radius = 0.07 + 0.19 * life;
            // It starts from nothing, and goes the same way.
            let thick = 0.26 * thick * (1.0 - life) * (life * 8.0).min(1.0);
            eye.puff(steam, at, radius, thick, i + 1);
        }
    }
    let wisp = fire.wisp();
    if wisp > 0.01 {
        eye.wisp(steam, top - Vec3::Y * 0.08, 0.6, time, 0.45 * wisp);
    }
}

/// The smoke alarm on the ceiling, its light on or off.
pub fn alarm(m: &mut Mesh, shines: &mut Mesh, at: Vec3, on: bool, night: f32) {
    let (wide, high) = (ALARM.x / 2.0, ALARM.y - 0.003);
    let point = |own: Vec3| at + own * vec3(1.0, -1.0, 1.0);
    round(m, point, [0.0, wide], [0.02, wide], 20, rgb(0xe6e0d2));
    round(
        m,
        point,
        [0.02, wide * 0.9],
        [high, wide * 0.73],
        20,
        rgb(0xf7f3e8),
    );
    disc(m, point, 0.02, wide, rgb(0xefe9dc));
    disc(m, point, high, wide * 0.73, rgb(0xfffdf6));
    for i in 0..10 {
        let way = Vec2::from_angle(i as f32 / 10.0 * TAU);
        let slit = [(0.022, -0.1), (0.046, -0.05), (0.046, 0.05), (0.022, 0.1)];
        let slit = slit.map(|(out, aside)| {
            let at = way * out + way.perp() * aside * out;
            point(vec3(at.x, high + 0.0005, at.y))
        });
        m.polygon(&slit, Vec3::NEG_Y, rgb(0xb9b2a4));
    }
    let lamp = if on { 0xff3b2f } else { 0x5a1f1a };
    disc(shines, point, ALARM.y, 0.011, rgb(lamp));
    if on {
        for i in 0..5 {
            let down = Vec3::Y * (0.0035 + i as f32 * 0.0006);
            let radius = Vec2::splat(0.52 - i as f32 * 0.09);
            let red = Colour(0xff4a35, 0.07 + 0.05 * night);
            m.floor_ellipse(at - down, radius, red);
        }
    }
}
