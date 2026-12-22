//! Tasti fisici del telefono (volume e accensione) letti da evdev,
//! in un thread: i Lumia li espongono come gpio-keys o pm8941-pwrkey.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    VolumeUp,
    VolumeDown,
    /// held for a second and a half: DeskBot stops all it is doing
    VolumeDownLong,
    /// Three fingers held still for a second, anywhere: DeskBot stops everything
    Stop,
    Power,
    PowerLong,
    /// Power and volume down together: a screenshot
    Screenshot,
    /// Hardware Home key (KEY_HOME): back to the home screen
    Home,
    /// Hardware Back key (KEY_BACK): one step back, as the back gesture
    Back,
    /// Hardware Menu / recent apps key (KEY_MENU, KEY_APPSELECT): the app
    /// switcher, as the recents button
    Recents,
}

/// Power held right now (the keys sit on two input devices: the combo for a
/// screenshot needs both)
static POWER_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static VOLDOWN_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The power press under way: its id, bit 31 once it is used (long press or
/// screenshot) so its release is not a short press too
static POWER_HELD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Seconds since the epoch of the last touch or key (screen timeout)
pub static LAST_ACTIVITY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Seconds since the shell started, on a monotonic clock: setting the date or
/// time must not look like hours of inactivity and turn the screen off
pub fn mono_secs() -> u64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_secs() + 1
}

/// Milliseconds on the same clock (double presses)
pub fn mono_ms() -> u64 {
    static START: std::sync::OnceLock<web_time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(web_time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// Screen currently off (shell state), refreshed every second by the screen
/// timeout tick: the double tap reads it from the touch thread
pub static SCREEN_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static WAKE_STATUS_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Double tap: two quick short taps within DOUBLE_TAP_MS. The status bar
/// can always toggle the display. Elsewhere, a tap pair can only wake it
/// when the user has selected the full-screen wake area.
const DOUBLE_TAP_MS: u64 = 500;
const TAP_MAX_MS: u64 = 300;
const STATUS_BAR_Y: i32 = 200;

/// Feeds touch events in; true when a double tap that should toggle the screen just completed
#[derive(Default)]
pub struct DoubleTap {
    down_at: u64,
    down_y: i32,
    cur_y: i32,
    last_tap_at: u64,
    last_tap_y: i32,
}

impl DoubleTap {
    pub fn feed(&mut self, kind: u16, code: u16, value: i32, now_ms: u64, wake_anywhere: bool) -> bool {
        use crate::evdev_lite::{ABS_MT_POSITION_Y, ABS_Y, BTN_TOUCH, EV_ABS, EV_KEY};
        if kind == EV_ABS && (code == ABS_MT_POSITION_Y || code == ABS_Y) {
            self.cur_y = value;
            return false;
        }
        if kind != EV_KEY || code != BTN_TOUCH {
            return false;
        }
        if value == 1 {
            self.down_at = now_ms;
            self.down_y = self.cur_y;
            return false;
        }
        if value != 0 || self.down_at == 0 || now_ms.saturating_sub(self.down_at) > TAP_MAX_MS {
            self.down_at = 0;
            return false;
        }
        self.down_at = 0;
        let y = self.down_y;
        let is_second = self.last_tap_at != 0 && now_ms.saturating_sub(self.last_tap_at) <= DOUBLE_TAP_MS;
        if !is_second {
            self.last_tap_at = now_ms;
            self.last_tap_y = y;
            return false;
        }
        let first_y = self.last_tap_y;
        self.last_tap_at = 0;
        wake_anywhere || (y < STATUS_BAR_Y && first_y < STATUS_BAR_Y)
    }
}

/// Three fingers anywhere, for a phone whose keys are broken: held still they
/// stop everything, swiped together they take a screenshot
#[derive(Default)]
pub struct Fingers {
    slot: usize,
    at: [Option<[i32; 2]>; 10],
    from: [[i32; 2]; 10],
    three: bool,
    moved: bool,
    swiped: bool,
    // each hold has its own number; it changes when the hold is over
    pub hold: u32,
}

#[derive(PartialEq, Debug)]
pub enum Three { Held(u32), Swipe }

/// (panel units, about a pixel) still / a swipe
const STILL: i32 = 90;
const SWIPE: i32 = 420;

impl Fingers {
    /// `Held`: a hold began; it counts if `hold` is the same a second later
    pub fn feed(&mut self, kind: u16, code: u16, value: i32) -> Option<Three> {
        use crate::evdev_lite::{ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_SLOT, ABS_MT_TRACKING_ID, EV_ABS};
        if kind == EV_ABS {
            let i = self.slot;
            match code {
                ABS_MT_SLOT => self.slot = value.clamp(0, 9) as usize,
                ABS_MT_TRACKING_ID => self.at[i] = if value < 0 { None } else { Some(self.at[i].unwrap_or(self.from[i])) },
                ABS_MT_POSITION_X | ABS_MT_POSITION_Y => {
                    let k = (code == ABS_MT_POSITION_Y) as usize;
                    match &mut self.at[i] { Some(p) => p[k] = value, None => self.from[i][k] = value }
                }
                _ => {}
            }
            return None;
        }
        if kind != 0 {
            return None;
        }
        // the packet is complete
        let down = self.at.iter().flatten().count();
        if down != 3 {
            if self.three { self.hold = self.hold.wrapping_add(1); }
            self.three = false;
            return None;
        }
        if !self.three {
            self.three = true;
            self.moved = false;
            self.swiped = false;
            self.hold = self.hold.wrapping_add(1);
            for i in 0..10 { if let Some(p) = self.at[i] { self.from[i] = p; } }
            return Some(Three::Held(self.hold));
        }
        let d: Vec<[i32; 2]> = (0..10).filter_map(|i| self.at[i].map(|p| [p[0] - self.from[i][0], p[1] - self.from[i][1]])).collect();
        if !self.moved && d.iter().any(|v| v[0].abs() > STILL || v[1].abs() > STILL) {
            self.moved = true;
            self.hold = self.hold.wrapping_add(1);
        }
        // all three the same way, once
        let far = |f: &dyn Fn(&[i32; 2]) -> i32| d.iter().all(|v| f(v) > SWIPE);
        if self.moved && !self.swiped && (far(&|v| v[0]) || far(&|v| -v[0]) || far(&|v| v[1]) || far(&|v| -v[1])) {
            self.swiped = true;
            return Some(Three::Swipe);
        }
        None
    }
}

/// the hold now under way, for the thread that waits for its second
static HOLD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn touch_activity() {
    LAST_ACTIVITY.store(mono_secs(), std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "native")]
pub fn listen<F: Fn(Key) + Send + Sync + Clone + 'static>(on_key: F) {
    use crate::evdev_lite::{enumerate, EV_KEY, KEY_APPSELECT, KEY_BACK, KEY_HOME, KEY_MENU, KEY_POWER, KEY_VOLUMEDOWN, KEY_VOLUMEUP};
    touch_activity();
    for mut dev in enumerate() {
        if !(dev.has_key(KEY_VOLUMEUP) || dev.has_key(KEY_VOLUMEDOWN) || dev.has_key(KEY_POWER) || dev.has_key(KEY_HOME) || dev.has_key(KEY_BACK) || dev.has_key(KEY_MENU) || dev.has_key(KEY_APPSELECT)) {
            // Touchscreen and the rest: only note that the user is there
            let on_key = on_key.clone();
            let _ = std::thread::Builder::new().name("touch-watch".into()).spawn(move || {
                let mut dt = DoubleTap::default();
                let mut fi = Fingers::default();
                loop {
                    let Ok(events) = dev.read_events() else { return };
                    touch_activity();
                    for ev in events {
                        use std::sync::atomic::Ordering::Relaxed;
                        let wake_anywhere = SCREEN_OFF.load(Relaxed) && !WAKE_STATUS_ONLY.load(Relaxed);
                        if dt.feed(ev.kind, ev.code, ev.value, mono_ms(), wake_anywhere) {
                            on_key(Key::Power);
                        }
                        let three = fi.feed(ev.kind, ev.code, ev.value);
                        HOLD.store(fi.hold, Relaxed);
                        match three {
                            Some(Three::Swipe) => on_key(Key::Screenshot),
                            Some(Three::Held(id)) => {
                                let on_key = on_key.clone();
                                std::thread::spawn(move || {
                                    std::thread::sleep(std::time::Duration::from_millis(1000));
                                    if HOLD.load(Relaxed) == id && !SCREEN_OFF.load(Relaxed) { on_key(Key::Stop); }
                                });
                            }
                            None => {}
                        }
                    }
                }
            });
            continue;
        }
        let on_key = on_key.clone();
        // Power: short press on release, long press after 600 ms held
        let held = &POWER_HELD;
        let _ = std::thread::Builder::new().name("keys".into()).spawn(move || loop {
            let Ok(events) = dev.read_events() else { return };
            for ev in events {
                if ev.kind != EV_KEY {
                    continue;
                }
                touch_activity();
                if ev.code == KEY_POWER {
                    use std::sync::atomic::Ordering::SeqCst;
                    if ev.value == 1 {
                        POWER_DOWN.store(true, SeqCst);
                        let id = (held.fetch_add(1, SeqCst) + 1) & 0x7fff_ffff;
                        held.store(id, SeqCst);
                        if VOLDOWN_DOWN.load(SeqCst) {
                            held.store(id | 0x8000_0000, SeqCst);
                            on_key(Key::Screenshot);
                            continue;
                        }
                        let on_key = on_key.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(600));
                            // Still the same press and not released: long press
                            if held.compare_exchange(id, id | 0x8000_0000, SeqCst, SeqCst).is_ok() {
                                on_key(Key::PowerLong);
                            }
                        });
                    } else if ev.value == 0 {
                        POWER_DOWN.store(false, SeqCst);
                        let v = held.load(SeqCst);
                        if v & 0x8000_0000 == 0 {
                            // Released before 600 ms: short press. Bump so the timer sees a new id
                            held.store((v + 1) & 0x7fff_ffff, SeqCst);
                            on_key(Key::Power);
                        } else {
                            held.store((v + 1) & 0x7fff_ffff, SeqCst);
                        }
                    }
                    continue;
                }
                if ev.code == KEY_VOLUMEDOWN {
                    use std::sync::atomic::Ordering::SeqCst;
                    VOLDOWN_DOWN.store(ev.value != 0, SeqCst);
                    if ev.value == 1 && POWER_DOWN.load(SeqCst) {
                        // the power press becomes part of the screenshot
                        POWER_HELD.fetch_or(0x8000_0000, SeqCst);
                        on_key(Key::Screenshot);
                        continue;
                    }
                    if ev.value == 1 {
                        static PRESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                        let id = PRESS.fetch_add(1, SeqCst) + 1;
                        let on_key = on_key.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(1500));
                            if VOLDOWN_DOWN.load(SeqCst) && PRESS.load(SeqCst) == id && !POWER_DOWN.load(SeqCst) {
                                on_key(Key::VolumeDownLong);
                            }
                        });
                    }
                    if ev.value == 2 && POWER_DOWN.load(SeqCst) {
                        continue;
                    }
                }
                // Solo la pressione (1) e la ripetizione (2), non il rilascio
                if ev.value == 0 {
                    continue;
                }
                match ev.code {
                    KEY_VOLUMEUP => on_key(Key::VolumeUp),
                    KEY_VOLUMEDOWN => on_key(Key::VolumeDown),
                    KEY_HOME if ev.value == 1 => on_key(Key::Home),
                    KEY_BACK if ev.value == 1 => on_key(Key::Back),
                    KEY_MENU | KEY_APPSELECT if ev.value == 1 => on_key(Key::Recents),
                    _ => {}
                }
            }
        });
    }
}

#[cfg(not(feature = "native"))]
pub fn listen<F: Fn(Key) + Send + Sync + Clone + 'static>(_on_key: F) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn finger(f: &mut Fingers, slot: i32, id: Option<i32>, x: i32, y: i32) -> Option<Three> {
        f.feed(3, 0x2f, slot);
        if let Some(id) = id { f.feed(3, 0x39, id); }
        if id != Some(-1) { f.feed(3, 0x35, x); f.feed(3, 0x36, y); }
        f.feed(0, 0, 0)
    }

    #[test]
    fn three_fingers() {
        let mut f = Fingers::default();
        assert_eq!(finger(&mut f, 0, Some(1), 100, 900), None);
        assert_eq!(finger(&mut f, 1, Some(2), 400, 900), None);
        let Some(Three::Held(h)) = finger(&mut f, 2, Some(3), 700, 900) else { panic!() };
        // a tremble is still a hold
        assert_eq!(finger(&mut f, 1, None, 420, 930), None);
        assert_eq!(f.hold, h);
        // one finger lifted: over
        finger(&mut f, 1, Some(-1), 0, 0);
        assert_ne!(f.hold, h);
        // back, and all three go down: one screenshot, no hold
        let Some(Three::Held(h)) = finger(&mut f, 1, Some(4), 400, 900) else { panic!() };
        let mut shots = 0;
        for k in 1..=20 {
            for (s, x) in [(0, 100), (1, 400), (2, 700)] {
                shots += (finger(&mut f, s, None, x, 900 + k * 40) == Some(Three::Swipe)) as i32;
            }
        }
        assert_eq!(shots, 1);
        assert_ne!(f.hold, h);
        for s in 0..3 { finger(&mut f, s, Some(-1), 0, 0); }
        // a pinch with three fingers is neither
        for s in 0..3 { finger(&mut f, s, Some(10 + s), 500, 900); }
        for k in 1..=20 {
            assert_eq!(finger(&mut f, 0, None, 500 - k * 30, 900), None);
            assert_eq!(finger(&mut f, 1, None, 500 + k * 30, 900), None);
        }
        // four or five fingers are not three
        for s in 0..5 { finger(&mut f, s, Some(20 + s), 500, 900); }
        let h = f.hold;
        assert_eq!(finger(&mut f, 0, None, 501, 900), None);
        assert_eq!(f.hold, h);
    }

    use crate::evdev_lite::{ABS_MT_POSITION_Y, BTN_TOUCH, EV_ABS, EV_KEY};

    fn tap(d: &mut DoubleTap, y: i32, down: u64, up: u64, wake_anywhere: bool) -> bool {
        d.feed(EV_ABS, ABS_MT_POSITION_Y, y, down, wake_anywhere);
        d.feed(EV_KEY, BTN_TOUCH, 1, down, wake_anywhere);
        d.feed(EV_KEY, BTN_TOUCH, 0, up, wake_anywhere)
    }

    #[test]
    fn wakes_anywhere_when_off() {
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 1200, 1000, 1080, true));
        assert!(tap(&mut d, 1200, 1300, 1380, true));
    }

    #[test]
    fn sleeps_only_on_status_bar_when_on() {
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 1200, 1000, 1080, false));
        assert!(!tap(&mut d, 1200, 1300, 1380, false));
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 60, 1000, 1080, false));
        assert!(tap(&mut d, 70, 1300, 1380, false));
    }

    #[test]
    fn status_bar_wake_requires_both_taps_in_the_top_strip() {
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 1200, 1000, 1080, false));
        assert!(!tap(&mut d, 60, 1300, 1380, false));
        assert!(!tap(&mut d, 60, 1600, 1680, false));
        assert!(tap(&mut d, 70, 1850, 1930, false));
    }

    #[test]
    fn slow_gap_or_long_press_is_not_double() {
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 60, 1000, 1080, false));
        assert!(!tap(&mut d, 60, 2000, 2080, false));
        let mut d = DoubleTap::default();
        assert!(!tap(&mut d, 60, 1000, 1080, false));
        assert!(!tap(&mut d, 60, 1300, 1900, false));
    }
}
