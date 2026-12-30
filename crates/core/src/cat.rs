//! The cat at the end of the bar: what its paws do while somebody types and moves the mouse.
//! It is told how many keys were pressed, never which.

/// How long a paw stays down after a key, and with the mouse after it has stopped, in looks.
const TAP: u32 = 3;
const GRIP: u32 = 24;
/// When it pulls the mouse back to the middle, holding it still.
const BACK: u32 = 16;
/// How long it waits for the next key before the right paw lies down.
const AWAKE: u32 = 24;
/// Looks without anything happening until it is enough to look less often.
const REST: u32 = 40;
/// How far the pointer goes, in pixels, until the little mouse is at its edge.
const REACH: f32 = 220.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub left: bool,
    pub right: bool,
    /// Somebody has just been typing.
    pub awake: bool,
    /// The right paw is at the mouse, not at the keys.
    pub grip: bool,
    pub click: bool,
    /// Where the mouse is on its mat, −1 to 1 both ways.
    pub mouse: (f32, f32),
}

/// What can be seen in one look.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// Keys pressed so far, and signs of a key being held.
    pub taps: u32,
    pub held: u32,
    pub pointer: (i32, i32),
    pub button: bool,
}

#[derive(Debug, Default)]
pub struct Cat {
    last: Option<Seen>,
    side: bool,
    left: u32,
    right: u32,
    grip: u32,
    awake: u32,
    quiet: u32,
    /// Where the mouse should be, and where it has got to.
    aim: (f32, f32),
    mouse: (f32, f32),
}

impl Cat {
    /// Called about thirty times a second.
    pub fn look(&mut self, now: Seen) -> Pose {
        let was = self.last.replace(now).unwrap_or(now);
        let (dx, dy) = ((now.pointer.0 - was.pointer.0) as f32, (now.pointer.1 - was.pointer.1) as f32);
        let moved = dx != 0.0 || dy != 0.0;
        for n in [&mut self.left, &mut self.right, &mut self.grip, &mut self.awake] {
            *n = n.saturating_sub(1);
        }
        if moved || now.button {
            self.grip = GRIP;
        }
        if moved {
            self.aim = ((self.aim.0 + dx / REACH).clamp(-1.0, 1.0), (self.aim.1 + dy / REACH).clamp(-1.0, 1.0));
        } else if self.grip < BACK {
            // So that there is room for the next move.
            self.aim = (0.0, 0.0);
        }
        // Not at once: a hand has some weight.
        let nearer = |v: f32, to: f32| if (to - v).abs() < 0.02 { to } else { v + (to - v) * 0.4 };
        let mouse = (nearer(self.mouse.0, self.aim.0), nearer(self.mouse.1, self.aim.1));
        let glides = mouse != self.mouse;
        self.mouse = mouse;
        let taps = now.taps.wrapping_sub(was.taps);
        if taps > 0 {
            // One after the other. With a paw at the mouse there is only one to type with.
            self.side = !self.side;
            if self.grip > 0 {
                (self.left, self.right) = (TAP, 0);
            } else if taps > 1 {
                (self.left, self.right) = (TAP, TAP);
            } else {
                (self.left, self.right) = if self.side { (TAP, 0) } else { (0, TAP) };
            }
        } else if now.held != was.held {
            // A key that is held keeps the paw where it is.
            let paw = if self.side || self.grip > 0 { &mut self.left } else { &mut self.right };
            *paw = TAP;
        }
        if taps > 0 || now.held != was.held {
            self.awake = AWAKE;
        }
        let busy = moved || now.button || taps > 0 || now.held != was.held || glides;
        self.quiet = if busy { 0 } else { self.quiet.saturating_add(1) };
        Pose { left: self.left > 0, right: self.right > 0 && self.grip == 0, awake: self.awake > 0, grip: self.grip > 0, click: now.button, mouse }
    }
    /// Nothing has happened for a while.
    pub fn rests(&self) -> bool {
        self.quiet > REST
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(taps: u32) -> Seen {
        Seen { taps, ..Default::default() }
    }
    #[test]
    fn paws_take_turns_and_come_up_again() {
        let mut c = Cat::default();
        assert_eq!(c.look(keys(5)), Pose::default(), "keys from before do not count");
        let a = c.look(keys(6));
        let b = c.look(keys(7));
        assert!(a.left != a.right && b.left != b.right && a.left != b.left);
        for _ in 0..TAP {
            c.look(keys(7));
        }
        assert_eq!(c.look(keys(7)), Pose { awake: true, ..Default::default() });
        for _ in 0..AWAKE {
            c.look(keys(7));
        }
        assert_eq!(c.look(keys(7)), Pose::default(), "it lies down");
        let both = c.look(keys(9));
        assert!(both.left && both.right);
    }
    #[test]
    fn a_held_key_keeps_the_paw_down() {
        let mut c = Cat::default();
        c.look(keys(0));
        let first = c.look(keys(1));
        for held in 1..20 {
            assert_eq!(c.look(Seen { held, ..keys(1) }), first);
        }
    }
    #[test]
    fn one_paw_goes_to_the_mouse_and_the_other_types() {
        let mut c = Cat::default();
        c.look(keys(0));
        let mut p = Pose::default();
        for i in 1..=6 {
            p = c.look(Seen { pointer: (i * 20, -i * 100), ..keys(i as u32) });
            assert!(p.grip && p.left && !p.right);
        }
        assert!(p.mouse.0 > 0.0 && p.mouse.0 < 1.0);
        assert!(p.mouse.1 < -0.8);
        let still = Seen { pointer: (120, -600), ..keys(6) };
        for _ in 0..80 {
            p = c.look(still);
            assert!(p.grip || p.mouse == (0.0, 0.0), "the mouse does not move by itself");
        }
        assert_eq!(p, Pose::default());
        assert!(c.rests());
        assert!(c.look(Seen { button: true, ..still }).click);
        assert!(!c.rests());
    }
}
