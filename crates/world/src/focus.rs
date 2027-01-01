//! What has your attention: walking, a window, the filing cabinet or a lift's board.

use crate::camera::Camera;

/// How long the camera takes to reach a window, or to come back.
const GLIDE: f32 = 0.35;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Glide {
    from: Camera,
    to: Camera,
    done: f32,
    /// How many seconds it takes.
    over: f32,
}

/// `W` names what can be focused.
#[derive(Debug, Clone)]
pub struct Focus<W> {
    subject: Option<W>,
    /// Where you stood before snapping.
    back: Option<Camera>,
    glide: Option<Glide>,
}

impl<W> Default for Focus<W> {
    fn default() -> Self {
        Focus {
            subject: None,
            back: None,
            glide: None,
        }
    }
}

impl<W: PartialEq> Focus<W> {
    pub fn on(&self) -> Option<&W> {
        self.subject.as_ref()
    }

    /// Whether the keys walk: nothing is focused and the camera is yours.
    pub fn walking(&self) -> bool {
        self.subject.is_none() && self.glide.is_none()
    }

    pub fn snapped(&self) -> bool {
        self.subject.is_some() && self.back.is_some()
    }

    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// Type from where you stand.
    pub fn stand(&mut self, subject: W) {
        self.subject = Some(subject);
    }

    /// Glide to `view`, square to the window.
    pub fn snap(&mut self, subject: W, camera: &Camera, view: Camera) {
        // On your way back from another, you come back to where that would have ended.
        let returning = self.glide.filter(|_| self.subject.is_none());
        let stood = returning.map_or(camera.landed(), |glide| glide.to);
        self.subject = Some(subject);
        self.back.get_or_insert(stood);
        self.glide_to(camera, view);
    }

    /// The same, but something else moves the camera there.
    pub fn climb(&mut self, subject: W, camera: &Camera, view: Camera) {
        self.snap(subject, camera, view);
        self.glide = None;
    }

    /// Back to what you were up at, having let go of something you held up there.
    /// `floor` is where you come down.
    pub fn perch(&mut self, subject: W, floor: Camera) {
        self.subject = Some(subject);
        self.back = Some(floor);
        self.glide = None;
    }

    /// Where you would come back to.
    pub fn floor(&self) -> Option<Camera> {
        self.back
    }

    /// The right view changed under a snapped window: it was resized, say.
    pub fn resnap(&mut self, camera: &Camera, view: Camera) {
        let heading = self.glide.map_or(*camera, |g| g.to);
        if self.snapped() && heading != view {
            self.glide_to(camera, view);
        }
    }

    /// Come back to here instead of to where you stood.
    pub fn come_back_to(&mut self, camera: Camera) {
        if let Some(back) = &mut self.back {
            *back = camera;
        }
    }

    /// Give the keyboard back and stay put: something else moves the camera.
    pub fn let_go(&mut self) {
        *self = Focus::default();
    }

    /// Give the keyboard back, returning to where you stood.
    pub fn release(&mut self, camera: &Camera) {
        self.release_over(camera, GLIDE);
    }

    /// The same, in so many seconds.
    pub fn release_over(&mut self, camera: &Camera, seconds: f32) {
        self.subject = None;
        if let Some(back) = self.back.take() {
            self.glide_to(camera, back);
            if let Some(glide) = &mut self.glide {
                glide.over = seconds;
            }
        }
    }

    fn glide_to(&mut self, from: &Camera, to: Camera) {
        self.glide = Some(Glide {
            from: *from,
            to,
            done: 0.0,
            over: GLIDE,
        });
    }

    /// Move the camera along. True while it is moving.
    pub fn advance(&mut self, camera: &mut Camera, dt: f32) -> bool {
        let Some(glide) = &mut self.glide else {
            return false;
        };
        glide.done += dt / glide.over;
        if glide.done >= 1.0 {
            *camera = glide.to;
            self.glide = None;
        } else {
            *camera = Camera::between(&glide.from, &glide.to, glide.done);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    const HERE: Camera = Camera {
        at: vec3(1.0, 1.65, 3.0),
        yaw: 0.4,
        pitch: 0.1,
    };
    const THERE: Camera = Camera {
        at: vec3(0.0, 1.7, -2.0),
        yaw: 0.0,
        pitch: 0.0,
    };

    fn settle(focus: &mut Focus<u32>, camera: &mut Camera) {
        while focus.advance(camera, 0.05) {}
    }

    #[test]
    fn a_snap_returns_you_exactly() {
        let mut camera = HERE;
        let mut focus = Focus::default();
        focus.snap(7, &camera, THERE);
        assert!(!focus.walking());
        settle(&mut focus, &mut camera);
        assert_eq!(camera, THERE);
        assert_eq!(focus.on(), Some(&7));

        focus.release(&camera);
        assert_eq!(focus.on(), None);
        assert!(!focus.walking(), "keys must not walk during the glide");
        settle(&mut focus, &mut camera);
        assert_eq!(camera, HERE);
        assert!(focus.walking());
    }

    #[test]
    fn comes_back_to_the_floor_after_a_hop() {
        let mut camera = HERE;
        camera.at.y += 0.2;
        let mut focus = Focus::default();
        focus.snap(7, &camera, THERE);
        settle(&mut focus, &mut camera);
        focus.release(&camera);
        settle(&mut focus, &mut camera);
        assert_eq!(camera, HERE);
    }

    #[test]
    fn standing_leaves_the_camera_alone() {
        let mut camera = HERE;
        let mut focus = Focus::default();
        focus.stand(7);
        assert!(!focus.walking() && !focus.snapped());
        settle(&mut focus, &mut camera);
        focus.release(&camera);
        assert!(focus.walking());
        assert_eq!(camera, HERE);
    }

    #[test]
    fn snapping_again_on_the_way_back_still_returns_you() {
        let mut camera = HERE;
        let mut focus = Focus::default();
        for _ in 0..3 {
            focus.snap(7, &camera, THERE);
            settle(&mut focus, &mut camera);
            focus.release(&camera);
            focus.advance(&mut camera, 0.1);
        }
        settle(&mut focus, &mut camera);
        assert_eq!(camera, HERE);
    }

    #[test]
    fn what_you_hold_up_there_does_not_bring_you_down() {
        let mut camera = HERE;
        let mut focus = Focus::default();
        focus.climb(7, &camera, THERE);
        assert!(!focus.gliding() && !focus.walking());
        camera = THERE;
        let floor = focus.floor().unwrap();
        focus.let_go();
        focus.stand(8);
        assert!(!focus.snapped());
        focus.perch(7, floor);
        assert!(!focus.advance(&mut camera, 0.1));
        focus.release_over(&camera, 1.0);
        focus.advance(&mut camera, 0.9);
        assert_ne!(camera, HERE);
        settle(&mut focus, &mut camera);
        assert_eq!(camera, HERE);
    }

    #[test]
    fn releasing_halfway_still_returns_you() {
        let mut camera = HERE;
        let mut focus = Focus::default();
        focus.snap(7, &camera, THERE);
        focus.advance(&mut camera, 0.1);
        focus.release(&camera);
        settle(&mut focus, &mut camera);
        assert_eq!(camera, HERE);
    }
}
