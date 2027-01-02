//! The rules of the world: how a directory becomes a room, and how you walk
//! and aim in it. Knows nothing about Wayland or the GPU.
//!
//! Lengths are metres. +x is right, +y is up, and you enter a room facing -z.
//! The origin is on the floor, 5 metres from the front wall and midway between the
//! side walls.

pub mod aim;
pub mod apps;
pub mod bag;
pub mod battery;
pub mod beeper;
pub mod belt;
pub mod board;
pub mod boom;
pub mod buds;
pub mod cabinet;
pub mod camera;
pub mod carry;
pub mod clerk;
pub mod clipboard;
pub mod coffee;
pub mod console;
pub mod doze;
pub mod focus;
pub mod front;
pub mod gun;
pub mod hall;
pub mod hands;
pub mod home;
pub mod hop;
pub mod jump;
pub mod ladder;
pub mod lamp;
pub mod lens;
pub mod lift;
pub mod machines;
pub mod map;
pub mod matches;
pub mod monitor;
pub mod night;
pub mod outlook;
pub mod porch;
pub mod rolodex;
pub mod roof;
pub mod room;
pub mod scan;
mod search;
pub mod sky;
pub mod trash;
pub mod travel;
pub mod units;
pub mod walkman;
pub mod workspace;

pub use glam;
