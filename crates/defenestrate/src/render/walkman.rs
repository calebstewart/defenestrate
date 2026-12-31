//! The Walkman: its body, and the label on the tape in it.

use super::{
    beeper::cut,
    mesh::{Colour, Mesh, rgb},
    rolodex::{Canvas, letters},
    text::Writer,
};
use defenestrate_world::{
    belt::Sight,
    walkman::{LABEL, LAMP, LAMPS, Level, Light, MUTE, NEXT, SIZE, STRIP, WHEEL},
};
use glam::{Vec2, vec2};
use resvg::tiny_skia::Pixmap;
use std::f32::consts::TAU;

const BODY: Colour = rgb(0x3d6c9e);
const RIDGE: Colour = rgb(0x5583b4);
const SIDE: Colour = rgb(0x223f60);
const SILVER: Colour = rgb(0xcfd2d4);
const SHINE: Colour = rgb(0xeef0f0);
const RECESS: Colour = rgb(0x2b2f36);
const RUBBER: Colour = rgb(0x17191c);
const RIB: Colour = rgb(0x747a82);
const RIB_SIDE: Colour = rgb(0x5c6168);

const ON: Colour = rgb(0xffb545);
const HALF: Colour = rgb(0xa8702f);
const OFF: Colour = rgb(0x4a2c27);
const OVER: Colour = rgb(0xff4a35);
/// The same while it is muted.
const DULL: Colour = rgb(0x7d4a3c);
const HALF_DULL: Colour = rgb(0x633b32);
/// There is nothing to turn up.
const DEAD: Colour = rgb(0x3b3230);

const ORANGE: Colour = rgb(0xff7a3d);
const ORANGE_SHINE: Colour = rgb(0xffa477);
const ORANGE_SIDE: Colour = rgb(0x6d2d16);
const PUSHED: Colour = rgb(0xff4a20);

const GLASS: Colour = rgb(0x22252b);
const TAPE: Colour = rgb(0xf3e6c8);
const HOLES: Colour = rgb(0x3a3230);
const PAPER: Colour = rgb(0xfffaf0);
const LINE: Colour = rgb(0xc4523a);
const INK: Colour = rgb(0x4a3324);

/// How many layers up the label is.
pub const ON_TAPE: f32 = 6.0;

/// Its label, with where the sound comes out.
pub fn label(writer: &mut Writer, name: &str) -> Pixmap {
    // Units to a dot.
    const FINE: f32 = 6.0;
    let size = LABEL.1 * FINE;
    let mut label = Canvas::new(size);
    label.rect(Vec2::ZERO, size, PAPER);
    label.rect(vec2(0.0, size.y - 14.0), vec2(size.x, 7.0), LINE);
    if !name.is_empty() {
        let line = letters(writer, name, 46.0, size.x - 12.0, None);
        label.write(&line, vec2(size.x / 2.0, 32.0), 0.5, INK, PAPER);
    }
    label.pixels
}

/// All but the label, showing this level, or none if there is nothing to turn up.
pub fn body(m: &mut Mesh, sight: &Sight, level: Option<Level>) {
    let mut face = |corners: &[Vec2], layer: f32, colour: Colour| {
        let corners: Vec<_> = corners.iter().map(|at| sight.point(*at, layer)).collect();
        m.polygon(&corners, glam::Vec3::Y, colour);
    };
    let block = |x: f32, y: f32, w: f32, h: f32| cut(vec2(x, y), vec2(w, h), 0.0);
    let (w, muted) = (SIZE.x, level.is_some_and(|level| level.muted));

    face(&cut(Vec2::splat(2.0), SIZE, 5.0), 0.0, SIDE);
    // The wheel turns with the level. Its ribs go up as it gets louder.
    face(
        &cut(WHEEL.0 + vec2(2.0, 0.0), vec2(17.0, 22.0), 3.0),
        1.0,
        RUBBER,
    );
    const APART: f32 = 4.4;
    let turned = level.map_or(0.0, |level| level.percent as f32 / 5.0 * 1.7);
    let first = APART - turned % APART;
    let ribs = |from: f32, to: f32| {
        (0..6)
            .map(move |rib| first + rib as f32 * APART + from - APART)
            .filter(move |y| *y >= from && *y <= to)
    };
    for y in ribs(6.5, 23.8) {
        face(&block(w - 2.0, y, 5.2, 1.7), 2.0, RIB_SIDE);
    }

    face(&cut(Vec2::ZERO, SIZE, 5.0), 3.0, BODY);
    let strip = [
        vec2(5.0, 0.0),
        vec2(w - 5.0, 0.0),
        vec2(w, 5.0),
        vec2(w, STRIP),
        vec2(0.0, STRIP),
        vec2(0.0, 5.0),
    ];
    face(&strip, 4.0, SILVER);
    let shine = [
        vec2(5.0, 0.0),
        vec2(w - 5.0, 0.0),
        vec2(w, 5.0),
        vec2(w - 3.0, 6.0),
        vec2(3.0, 6.0),
        vec2(0.0, 5.0),
    ];
    face(&shine, 5.0, SHINE);
    face(&block(0.0, STRIP, w, 1.6), 4.0, SIDE);
    face(
        &cut(WHEEL.0 + vec2(0.0, 1.5), vec2(15.0, 20.0), 2.0),
        5.0,
        RECESS,
    );
    for y in ribs(8.0, 23.8) {
        face(&block(w - 12.0, y, 12.0, 1.9), 6.0, RIB);
    }

    face(
        &cut(LAMPS - vec2(2.3, 2.5), vec2(49.0, 13.0), 2.0),
        5.0,
        RECESS,
    );
    let lights = level.map(Level::lights);
    for lamp in 0..defenestrate_world::walkman::LIGHTS {
        let colour = match lights.map(|lights| lights[lamp]) {
            None => DEAD,
            Some(Light::Off) => OFF,
            Some(Light::Half) if muted => HALF_DULL,
            Some(Light::Half) => HALF,
            Some(_) if muted => DULL,
            Some(Light::On) => ON,
            Some(Light::Over) => OVER,
        };
        let at = LAMPS + vec2(lamp as f32 * NEXT, 0.0);
        face(&cut(at, LAMP, 0.0), 6.0, colour);
    }

    let (at, size) = MUTE;
    if muted {
        let glow = cut(at - 1.5, size + 3.0, 3.0);
        face(&glow, 5.0, Colour(PUSHED.0, 0.4));
    }
    face(
        &cut(at + vec2(0.0, 1.5), size - vec2(0.0, 1.0), 2.0),
        6.0,
        ORANGE_SIDE,
    );
    if muted {
        face(
            &cut(at + vec2(1.0, 3.5), vec2(10.0, 10.4), 1.5),
            7.0,
            PUSHED,
        );
    } else {
        face(&cut(at, vec2(12.0, 12.5), 2.0), 7.0, ORANGE);
        face(
            &cut(at + vec2(1.5, 1.0), vec2(9.0, 3.0), 1.0),
            8.0,
            ORANGE_SHINE,
        );
    }

    face(&cut(vec2(8.0, 38.0), vec2(72.0, 52.0), 4.0), 4.0, RIDGE);
    face(&cut(vec2(10.0, 40.0), vec2(68.0, 48.0), 3.0), 5.0, GLASS);
    // Its layers are below that of the label.
    face(&cut(vec2(15.0, 44.0), vec2(58.0, 39.0), 2.0), 5.5, TAPE);
    face(&cut(vec2(25.0, 64.0), vec2(38.0, 13.0), 6.0), 6.0, HOLES);
    for x in [33.0, 55.0] {
        let round = |radius: f32| -> [Vec2; 12] {
            let corner = |i: usize| Vec2::from_angle(TAU * i as f32 / 12.0) * radius;
            std::array::from_fn(|i| vec2(x, 70.5) + corner(i))
        };
        face(&round(4.6), 7.0, TAPE);
        face(&round(2.0), 8.0, HOLES);
    }
    for (y, long) in [(99.0, 72.0), (105.0, 72.0), (111.0, 38.0)] {
        face(&block(8.0, y, long, 3.0), 4.0, SILVER);
    }
}
