//! Watches how much is typed and where the pointer goes, for the cat on the bar. Which keys they
//! are is not looked at, and nothing is kept.
use crate::{keys, util, Post};
use smooth_core::cat::{Cat, Pose, Seen};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};

static WATCHING: AtomicU32 = AtomicU32::new(0);

pub fn start(post: Post<Pose>) {
    let me = WATCHING.fetch_add(1, Relaxed) + 1;
    util::thread("cat", move || {
        let (mut cat, mut was) = (Cat::default(), Pose::default());
        while WATCHING.load(Relaxed) == me {
            let button = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
            let now = cat.look(Seen { taps: keys::TAPS.load(Relaxed), held: keys::REPEATS.load(Relaxed), pointer: util::cursor(), button });
            if now != was {
                was = now;
                post(now);
            }
            std::thread::sleep(Duration::from_millis(if cat.rests() { 90 } else { 33 }));
        }
    });
}
pub fn stop() {
    WATCHING.fetch_add(1, Relaxed);
}
