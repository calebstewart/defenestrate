//! A hop on the spot, or on the way. It gets you over nothing.

/// How high it takes you, in metres, and how long, in seconds: about what
/// gravity makes of it.
pub const HEIGHT: f32 = 0.3;
pub const TIME: f32 = 0.5;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hop {
    /// Seconds since your feet left the floor, while they are off it.
    time: Option<f32>,
}

impl Hop {
    /// Push off. Does nothing in the air.
    pub fn start(&mut self) {
        self.time.get_or_insert(0.0);
    }

    pub fn in_air(&self) -> bool {
        self.time.is_some()
    }

    /// Go on for `dt` seconds. True if you moved, also when that was to land.
    pub fn advance(&mut self, dt: f32) -> bool {
        let Some(time) = self.time else {
            return false;
        };
        self.time = Some(time + dt).filter(|time| *time < TIME);
        true
    }

    /// How far off the floor you are.
    pub fn height(&self) -> f32 {
        let t = self.time.unwrap_or(0.0) / TIME;
        4.0 * HEIGHT * t * (1.0 - t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The height after every frame, until you land.
    fn heights(hop: &mut Hop, dt: f32) -> Vec<f32> {
        let mut heights = vec![];
        while hop.advance(dt) {
            heights.push(hop.height());
        }
        heights
    }

    #[test]
    fn goes_up_and_comes_down() {
        for dt in [1.0 / 144.0, 1.0 / 60.0, 0.05] {
            let mut hop = Hop::default();
            hop.start();
            let heights = heights(&mut hop, dt);
            let top = heights.iter().copied().fold(0.0, f32::max);
            assert!((HEIGHT * 0.95..=HEIGHT).contains(&top), "{top}");
            let turns = heights.windows(3).filter(|h| h[1] > h[0] && h[1] > h[2]);
            assert!(turns.count() <= 1, "{heights:?}");
            assert!(heights.iter().all(|h| *h >= 0.0));
            assert_eq!(heights.last(), Some(&0.0));
            assert!((heights.len() as f32 * dt - TIME).abs() <= dt * 1.01);
            assert!(!hop.in_air());
        }
    }

    #[test]
    fn there_is_no_double_jump() {
        let mut hop = Hop::default();
        assert!(!hop.advance(0.1));
        hop.start();
        hop.advance(0.3);
        let before = hop;
        hop.start();
        assert_eq!(hop, before);
        heights(&mut hop, 0.01);
        hop.start();
        assert!(hop.in_air());
    }
}
