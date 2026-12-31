//! The rules of the world: how a directory becomes a room, and how you walk
//! and aim in it. Knows nothing about Wayland or the GPU.
//!
//! Lengths are metres. +x is right, +y is up, and you enter a room facing -z.

pub mod aim;
pub mod camera;
pub mod focus;
pub mod room;
pub mod scan;

pub use glam;
