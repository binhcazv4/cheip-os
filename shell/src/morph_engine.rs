//! The MORPH engine: two eyes that flow into any shape. One file with no
//! dependencies, shared as it is by cheip-shell and DeskBot.
//!
//! Everything on the screen is a handful of pieces (a rounded box that can
//! turn into any shape of the atlas). Each piece is a signed distance, so a
//! change of shape is a mix of two numbers per pixel: it flows, it can be
//! interrupted anywhere, and there is nothing to compute ahead or to store
//! per frame. Springs drive every number and keep the finger's speed.
//! `step` says when nothing moves any more: then no frame is drawn at all.

/// 8x6 cells of 96x96 texels, see tools/morph_sdf.py
pub const ATLAS: &[u8] = include_bytes!("morph_atlas.bin");
const COLS: usize = 8;
const ROWS: usize = 6;
const CELL: usize = 96;
/// shapes an eye can take besides the plain one
pub const SHAPES: usize = 30;
const DIGIT0: u8 = 31;
const QUESTION: u8 = 41;
const BANG: u8 = 42;
const ZED: u8 = 43;
const SPARKLE: u8 = 15;
/// widths of the digits, their height = 1
const ADV: [f32; 10] = [0.871, 0.563, 0.755, 0.757, 0.812, 0.781, 0.788, 0.693, 0.789, 0.788];
const MAXP: usize = 16;

// ---- expressions -------------------------------------------------------

/// opening, size, vertical shift (x eye height), tilt (degrees), shape: left
/// then right; where both look; one extra: 1 tear, 2 Zz, 3 blush, 4 sweat,
/// 5 ?, 6 !, 7 sparkle
pub struct Expr {
    pub name: &'static str,
    o: [f32; 2],
    s: [f32; 2],
    y: [f32; 2],
    t: [f32; 2],
    sh: [u8; 2],
    look: [f32; 2],
    ext: u8,
}

#[allow(clippy::too_many_arguments)]
const fn e(name: &'static str, o: [f32; 2], s: [f32; 2], y: [f32; 2], t: [f32; 2], sh: [u8; 2], look: [f32; 2], ext: u8) -> Expr {
    Expr { name, o, s, y, t, sh, look, ext }
}
const I: [f32; 2] = [1.0, 1.0];
const Z: [f32; 2] = [0.0, 0.0];

/// the first 45 keep DeskBot's order
pub const EXPR: [Expr; 65] = [
    e("neutral", I, I, Z, Z, [0, 0], Z, 0),
    e("happy", I, I, Z, Z, [10, 10], [0.0, -4.0], 0),
    e("laughing", I, I, Z, Z, [1, 1], [0.0, -6.0], 0),
    e("funny", I, I, Z, Z, [6, 7], Z, 0),
    e("loving", I, I, Z, Z, [3, 3], Z, 0),
    e("kissy", I, [0.9, 1.05], Z, Z, [10, 3], Z, 3),
    e("winking", I, I, Z, Z, [0, 10], Z, 0),
    e("silly", [1.15, 0.6], [1.2, 0.6], Z, Z, [0, 0], [6.0, 0.0], 0),
    e("surprised", [1.2, 1.2], [1.1, 1.1], [-0.05, -0.05], Z, [0, 0], [0.0, -6.0], 6),
    e("shocked", I, [0.8, 0.8], Z, Z, [21, 21], Z, 4),
    e("sad", [0.75, 0.75], I, [0.12, 0.12], [-14.0, 14.0], [0, 0], [0.0, 8.0], 0),
    e("crying", [0.75, 0.75], I, [0.12, 0.12], [-14.0, 14.0], [0, 0], [0.0, 8.0], 1),
    e("angry", [0.6, 0.6], I, [-0.05, -0.05], [16.0, -16.0], [0, 0], Z, 0),
    e("furious", I, [1.0, 1.0], Z, [8.0, -8.0], [19, 19], Z, 0),
    e("embarrassed", [0.55, 0.55], I, [0.05, 0.05], Z, [0, 0], [-10.0, 10.0], 3),
    e("thinking", [0.9, 0.9], I, Z, Z, [0, 0], [16.0, -16.0], 5),
    e("confused", [1.0, 0.55], [1.1, 0.8], [0.0, 0.05], [0.0, -10.0], [8, 0], Z, 5),
    e("cool", [0.38, 0.38], [1.15, 1.15], Z, Z, [0, 0], Z, 0),
    e("relaxed", I, I, Z, Z, [2, 2], Z, 0),
    e("delicious", I, [1.0, 1.0], Z, Z, [22, 6], Z, 0),
    e("confident", [0.62, 0.62], I, Z, [8.0, -8.0], [0, 0], [0.0, -4.0], 0),
    e("sleepy", [0.3, 0.3], I, [0.25, 0.25], Z, [0, 0], Z, 2),
    e("asleep", I, I, [0.3, 0.3], Z, [9, 9], Z, 2),
    e("dizzy", I, I, Z, Z, [8, 8], Z, 0),
    e("dead", I, I, Z, Z, [4, 4], Z, 0),
    e("starstruck", I, [1.05, 1.05], Z, Z, [5, 5], Z, 7),
    e("scared", [1.1, 1.1], [0.7, 0.7], [0.05, 0.05], Z, [27, 27], [0.0, 6.0], 4),
    e("bored", I, [0.95, 0.95], [0.1, 0.1], Z, [11, 11], [0.0, 8.0], 0),
    e("suspicious", [0.45, 0.8], I, Z, Z, [0, 0], [18.0, 0.0], 0),
    e("skeptical", [1.0, 0.5], I, [-0.1, 0.05], [0.0, -8.0], [0, 0], Z, 0),
    e("proud", I, I, Z, Z, [10, 10], [0.0, -12.0], 7),
    e("relieved", I, I, Z, Z, [2, 2], [0.0, 6.0], 4),
    e("determined", [0.55, 0.55], [1.1, 1.1], Z, [10.0, -10.0], [0, 0], Z, 0),
    e("shy", [0.6, 0.6], [0.85, 0.85], [0.08, 0.08], Z, [0, 0], [10.0, 12.0], 3),
    e("mischievous", I, I, Z, [12.0, -4.0], [23, 23], [-14.0, 0.0], 0),
    e("grateful", I, I, Z, Z, [16, 16], Z, 3),
    e("playful", I, I, Z, Z, [29, 29], Z, 0),
    e("nervous", [0.9, 0.9], [0.8, 0.8], Z, Z, [27, 0], [-6.0, 0.0], 4),
    e("annoyed", [0.45, 0.45], I, [-0.08, -0.08], Z, [0, 0], [0.0, -2.0], 0),
    e("hopeful", [1.1, 1.1], I, Z, Z, [15, 15], [0.0, -14.0], 0),
    e("lonely", [0.7, 0.7], [0.8, 0.8], [0.1, 0.1], [-6.0, 6.0], [0, 0], [0.0, 14.0], 0),
    e("focused", [0.5, 0.5], [1.2, 1.2], Z, Z, [24, 24], Z, 0),
    e("connecting", [0.5, 0.5], [0.6, 0.6], Z, Z, [0, 0], Z, 0),
    e("listening", [1.15, 1.15], [1.08, 1.08], Z, Z, [0, 0], Z, 0),
    e("charging", [0.85, 0.85], I, [0.05, 0.05], Z, [0, 0], Z, 0),
    // one for each of the other shapes
    e("night", I, I, Z, [-8.0, -8.0], [12, 12], Z, 2),
    e("tears", I, [0.95, 0.95], [0.05, 0.05], Z, [13, 13], Z, 0),
    e("rich", I, I, Z, Z, [14, 14], Z, 7),
    e("magic", I, [1.1, 0.9], Z, Z, [15, 5], Z, 7),
    e("spring", I, [1.05, 1.05], Z, Z, [16, 16], Z, 0),
    e("daydream", I, [1.1, 1.1], [-0.05, -0.05], Z, [17, 17], [0.0, -8.0], 0),
    e("electric", I, [1.1, 1.1], Z, Z, [18, 18], Z, 0),
    e("hot", I, I, Z, Z, [19, 19], Z, 4),
    e("healing", I, [0.9, 0.9], Z, Z, [20, 20], Z, 0),
    e("hypnotized", I, I, Z, Z, [21, 8], Z, 0),
    e("hungry", I, I, Z, Z, [22, 22], Z, 0),
    e("cat", I, [1.05, 1.05], Z, Z, [23, 23], Z, 0),
    e("sly", I, [1.15, 1.15], Z, [10.0, -10.0], [24, 24], [8.0, 0.0], 0),
    e("robot", I, I, Z, [0.0, 0.0], [25, 14], Z, 0),
    e("cold", I, I, Z, Z, [26, 26], Z, 0),
    e("queasy", I, I, Z, Z, [27, 27], [0.0, 4.0], 0),
    e("singing", I, I, Z, Z, [28, 28], Z, 0),
    e("paw", I, [1.05, 1.05], Z, Z, [29, 29], Z, 0),
    e("heartbroken", I, I, [0.05, 0.05], Z, [30, 30], [0.0, 6.0], 0),
    e("sulky", I, [0.95, 0.95], Z, [8.0, -8.0], [11, 11], [-12.0, 4.0], 0),
];

/// a DeskBot emotion name to its expression
pub fn emotion(name: &str) -> i32 {
    let n = name.trim().to_lowercase();
    if let Some(i) = EXPR.iter().position(|x| x.name == n) {
        return i as i32;
    }
    match n.as_str() {
        "joy" => 1,
        "love" => 4,
        "excited" => 25,
        _ => 0,
    }
}

// ---- springs -------------------------------------------------------------

#[derive(Clone, Copy, Default, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    a: f32,
    // an eased move under way: from (place, speed, acceleration), to, time, length
    plan: Option<([f32; 3], f32, f32, f32)>,
}

impl Spring {
    pub fn at(x: f32) -> Self {
        Spring { x, ..Spring::default() }
    }
    /// Eases in and out: speeds up gently, slows down gently, in `len`
    /// seconds. What already moves (a finger let go, a change half way) goes
    /// on at its speed. True while it moves
    fn ease(&mut self, dt: f32, to: f32, len: f32) -> bool {
        if self.plan.is_none_or(|p| p.1 != to) {
            if self.x == to && self.v == 0.0 {
                self.a = 0.0;
                self.plan = None;
                return false;
            }
            let d = to - self.x;
            // so fast already that it would shoot past: shorter
            let most = if self.v * d > 0.0 { (2.0 * d / self.v).max(0.1) } else { len };
            self.plan = Some(([self.x, self.v, if most < len { 0.0 } else { self.a }], to, 0.0, len.min(most)));
        }
        let Some((f, _, t, l)) = &mut self.plan else { return false };
        *t += dt;
        let s = *t / *l;
        if s >= 1.0 {
            *self = Spring::at(to);
            return true;
        }
        // the smoothest way between the two (least jerk): a quintic
        let (d, v, a) = (to - f[0], f[1] * *l, f[2] * *l * *l);
        let c = [v, a / 2.0, 10.0 * d - 6.0 * v - 1.5 * a, -15.0 * d + 8.0 * v + 1.5 * a, 6.0 * d - 3.0 * v - 0.5 * a];
        self.x = f[0] + s * (c[0] + s * (c[1] + s * (c[2] + s * (c[3] + s * c[4]))));
        self.v = (c[0] + s * (2.0 * c[1] + s * (3.0 * c[2] + s * (4.0 * c[3] + s * 5.0 * c[4])))) / *l;
        self.a = (2.0 * c[1] + s * (6.0 * c[2] + s * (12.0 * c[3] + s * 20.0 * c[4]))) / (*l * *l);
        true
    }
    /// w: speed (1/s), z: 1 = no overshoot. The exact solution, so a slow
    /// frame lands where two quick ones would. True while it moves
    fn to(&mut self, dt: f32, to: f32, w: f32, z: f32, eps: f32) -> bool {
        self.plan = None;
        self.a = 0.0;
        let d = self.x - to;
        if d.abs() < eps && self.v.abs() < eps * w {
            let was = d != 0.0 || self.v != 0.0;
            *self = Spring::at(to);
            return was;
        }
        if z >= 0.999 {
            let c = self.v + w * d;
            let k = (-w * dt).exp();
            self.x = to + (d + c * dt) * k;
            self.v = (self.v - c * w * dt) * k;
        } else {
            let wd = w * (1.0 - z * z).sqrt();
            let b = (self.v + z * w * d) / wd;
            let k = (-z * w * dt).exp();
            let (s, c) = (wd * dt).sin_cos();
            self.x = to + k * (d * c + b * s);
            self.v = k * (self.v * c - (d * wd + z * w * b) * s);
        }
        true
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
/// leaves with the finger (what moves it eases by itself), arrives gently
fn lands(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * (1.0 + t * (1.0 - t))
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- what the engine is told ----------------------------------------------

/// The surfaces: 0 home, 1 apps, 2 controls, 3 recents, 4 notifications, 5 password
#[derive(Clone, Default)]
pub struct Input {
    /// the window, logical pixels
    pub w: f32,
    pub h: f32,
    pub inset: f32,
    /// no animation: every change is there at once
    pub still: bool,
    pub expr: i32,
    pub look: (f32, f32),
    pub mode: i32,
    /// where the finger holds the surface; None: it goes to `open`
    pub drag: Option<f32>,
    pub open: bool,
    /// an app's window covers the place of the eyes
    pub hide: bool,
    /// 0 none, 1 listening, 2 thinking, 3 speaking, 4 connecting
    pub bot: i32,
    /// music bounce / call pulse, 0..1
    pub beat: f32,
    /// the eyes show the time (HH:MM)
    pub clock: bool,
    pub time: String,
    /// the eyes show a level (volume), 0..1
    pub hud: Option<f32>,
    /// one eye is a message
    pub peek: bool,
    /// 0 none, 1 charging, 2 low battery, 3 notifications
    pub dot: i32,
    // what the surfaces hold, so that the pieces land on it
    pub sliders: [f32; 2],
    pub toggles: Vec<bool>,
    pub apps: usize,
    pub scroll: f32,
    pub recents: usize,
    pub notifs: usize,
    /// DeskBot's console: the panel's height, and whether it is an outline
    pub panel: f32,
    pub panel_line: bool,
}

/// One piece: a box (centre, half size, corner, turn) mixed with up to two shapes
#[derive(Clone, Copy, Default, Debug)]
pub struct Piece {
    pub c: (f32, f32),
    pub b: (f32, f32),
    pub r: f32,
    pub rot: f32,
    /// line width of an outline; 0 = filled
    pub line: f32,
    /// atlas cells and how much of each; the rest is the box
    pub s: [(u8, f32); 2],
    /// half size of the shapes
    pub g: (f32, f32),
    /// how much it flows into the pieces before it, pixels
    pub k: f32,
    /// its skin ripples: the third and fourth way a drop swings, pixels
    pub wave: f32,
}

#[derive(Clone, Default, Debug)]
pub struct Layer {
    pub col: [f32; 4],
    pub p: Vec<Piece>,
}

#[derive(Clone, Copy)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    line: f32,
}

fn mixr(a: R, b: R, t: f32) -> R {
    R { x: mix(a.x, b.x, t), y: mix(a.y, b.y, t), w: mix(a.w, b.w, t), h: mix(a.h, b.h, t), r: mix(a.r, b.r, t), line: b.line }
}

impl R {
    fn piece(self) -> Piece {
        let b = ((self.w / 2.0).max(0.0), (self.h / 2.0).max(0.0));
        Piece { c: (self.x + self.w / 2.0, self.y + self.h / 2.0), b, r: self.r.min(b.0).min(b.1), ..Default::default() }
    }
}

struct Eye {
    o: Spring,
    s: Spring,
    y: Spring,
    t: Spring,
    sh: [Spring; SHAPES + 1],
}

pub struct Engine {
    eyes: [Eye; 2],
    // the skin of the drops swings after every push, and comes to rest
    skin: Spring,
    // where the eyes were looking a moment ago: they drag a tail behind
    trail: [Spring; 2],
    was_expr: i32,
    look: [Spring; 2],
    beat: Spring,
    /// 0 = the eyes, 1 = the surface
    pub p: Spring,
    last_drag: Option<f32>,
    pub mode: i32,
    /// 1 = there, 0 = away under an app
    vis: Spring,
    /// one pill for both eyes (an app that closed), 0..1
    merge: Spring,
    pub clock: Spring,
    digits: String,
    pub hud: Spring,
    hud_v: Spring,
    pub peek: Spring,
    orbit: Spring,
    turn: f32,
    bounce: Spring,
    bars: Spring,
    level: f32,
    level_to: f32,
    quiet: f32,
    since: f32,
    bot: i32,
    phase: f32,
    ext: u8,
    ext_s: Spring,
    dot: i32,
    dot_s: Spring,
    blink: f32,
    wake: Spring,
    /// a pixel or two aside now and then: the panel does not wear in one place
    drift: (f32, f32),
    blinks: u32,
}

impl Default for Engine {
    fn default() -> Self {
        let eye = || Eye { o: Spring::at(1.0), s: Spring::at(1.0), y: Spring::default(), t: Spring::default(), sh: [Spring::default(); SHAPES + 1] };
        Engine {
            skin: Spring::default(),
            trail: Default::default(),
            was_expr: 0,
            eyes: [eye(), eye()],
            look: Default::default(),
            beat: Default::default(),
            p: Default::default(),
            last_drag: None,
            mode: 0,
            vis: Spring::at(1.0),
            merge: Default::default(),
            clock: Default::default(),
            digits: String::new(),
            hud: Default::default(),
            hud_v: Default::default(),
            peek: Default::default(),
            orbit: Default::default(),
            turn: 0.0,
            bounce: Default::default(),
            bars: Default::default(),
            level: 0.0,
            level_to: 0.0,
            quiet: 0.0,
            since: 0.0,
            bot: 0,
            phase: 0.0,
            ext: 0,
            ext_s: Default::default(),
            dot: 0,
            dot_s: Default::default(),
            blink: 1.0,
            wake: Spring::at(1.0),
            drift: (0.0, 0.0),
            blinks: 0,
        }
    }
}

const BLINK_S: f32 = 0.19;

impl Engine {
    /// the eyes close and open once
    pub fn blink(&mut self) {
        self.blink = 0.0;
        self.blinks += 1;
    }
    /// the screen came on: the eyes open
    pub fn wake(&mut self) {
        self.wake = Spring::default();
    }
    /// an app's window just shrank to one pill in the eyes' place
    pub fn from_app(&mut self) {
        self.vis = Spring::at(1.0);
        self.merge = Spring::at(1.0);
    }
    /// away from the screen: next time it starts from the plain eyes
    pub fn reset(&mut self) {
        let (drift, blinks) = (self.drift, self.blinks);
        *self = Engine { drift, blinks, ..Default::default() };
    }
    /// how loud the voice is now, 0..1
    pub fn voice(&mut self, v: f32) {
        self.level_to = self.level_to.max(v.clamp(0.0, 1.0));
    }

    /// Everything moves on by dt seconds. False: nothing moves any more, the
    /// next frame would be the same as this one
    pub fn step(&mut self, dt: f32, i: &Input) -> bool {
        // still: far enough ahead that every spring has arrived
        let dt = if i.still { 10.0 } else { dt.clamp(0.0, 0.05) };
        let mut on = false;
        let x = &EXPR[(i.expr.max(0) as usize).min(EXPR.len() - 1)];

        // --- the surface: the finger's speed goes on after it lets go
        if i.mode != 0 {
            self.mode = i.mode;
        }
        if let Some(d) = i.drag {
            if let Some(l) = self.last_drag {
                if dt > 0.0 {
                    self.p.v = mix(self.p.v, (d - l) / dt, 0.55);
                }
            } else {
                self.p.v = 0.0;
            }
            self.p = Spring { x: d, v: self.p.v, ..Spring::default() };
            self.last_drag = Some(d);
            on = true;
        } else {
            self.last_drag = None;
            let to = if i.open && i.mode != 0 { 1.0 } else { 0.0 };
            let was = self.p.x;
            on |= self.p.ease(dt, to, if to > 0.5 { 0.54 } else { 0.48 });
            if self.p.x >= 1.0 && to > 0.5 {
                self.p = Spring::at(1.0);
            }
            if self.p.x <= 0.0 && to < 0.5 {
                // the pieces land as eyes: what is left of the speed bounces them
                let v = self.p.v;
                self.p = Spring::default();
                if was > 0.0 && !i.still {
                    // the drops fall together: a splash
                    self.skin.v -= 13.0;
                    on = true;
                }
                if v < -0.2 && !i.still {
                    for e in &mut self.eyes {
                        e.s.v += (-v * 0.45).min(2.6);
                        e.o.v -= (-v * 0.5).min(3.0);
                    }
                    on = true;
                }
            }
            if self.p.x == 0.0 && self.p.v == 0.0 {
                self.mode = 0;
            }
        }

        // --- the face
        if i.bot != self.bot {
            self.bot = i.bot;
            self.since = 0.0;
            self.quiet = 0.0;
        }
        self.since += dt;
        let talking = matches!(i.bot, 1 | 3);
        // the voice: quick up, slower down
        self.level_to *= (1.0 - dt * 5.0).max(0.0);
        if self.level_to < 0.004 {
            self.level_to = 0.0;
        }
        let up = if self.level_to > self.level { 25.0 } else { 8.0 };
        self.level += (self.level_to - self.level) * (dt * up).min(1.0);
        if self.level < 0.004 && self.level_to == 0.0 {
            self.level = 0.0;
        }
        self.quiet = if self.level > 0.02 { 0.0 } else { self.quiet + dt };
        on |= self.level > 0.0;
        let loud = if talking { self.level.sqrt() } else { 0.0 };
        for (n, e) in self.eyes.iter_mut().enumerate() {
            let talk = if talking { 0.9 + 0.3 * loud } else { 1.0 };
            if talking {
                on |= e.o.to(dt, x.o[n] * talk, 34.0, 0.8, 0.002);
                on |= e.s.to(dt, x.s[n] * (1.0 + 0.08 * loud), 18.0, 0.9, 0.002);
            } else {
                on |= e.o.ease(dt, x.o[n], 0.34);
                on |= e.s.ease(dt, x.s[n], 0.36);
            }
            on |= e.y.ease(dt, x.y[n], 0.36);
            on |= e.t.ease(dt, x.t[n], 0.36);
            for (c, s) in e.sh.iter_mut().enumerate() {
                let to = if c != 0 && c == x.sh[n] as usize { 1.0 } else { 0.0 };
                if s.x != to || s.v != 0.0 {
                    on |= s.ease(dt, to, 0.36);
                }
            }
        }
        let lk = [x.look[0] + i.look.0, x.look[1] + i.look.1];
        for n in 0..2 {
            on |= self.look[n].ease(dt, lk[n], 0.30);
        }
        for n in 0..2 {
            on |= self.trail[n].to(dt, self.look[n].x, 11.0, 1.0, 0.05);
        }
        if self.was_expr != i.expr {
            self.was_expr = i.expr;
            self.skin.v += 9.0;
        }
        if i.still {
            self.skin = Spring::default();
        }
        // (a push while it still swings adds up, but not without end)
        self.skin.v = self.skin.v.clamp(-16.0, 16.0);
        let swings = self.skin.to(dt, 0.0, 15.0, 0.25, 0.03);
        // (nobody sees it under a surface: no frames for it)
        on |= swings && self.p.x < 0.5;
        on |= self.beat.to(dt, i.beat, 19.0, 0.62, 0.004);
        if self.blink < 1.0 {
            let was = self.blink;
            self.blink = (self.blink + dt / BLINK_S).min(1.0);
            // while the eyes are shut they may move over unseen
            if was < 0.5 && self.blink >= 0.5 {
                self.skin.v += 3.5;
            }
            if was < 0.5 && self.blink >= 0.5 && self.blinks % 9 == 0 {
                let k = (self.blinks / 9) as f32;
                self.drift = ((k * 2.4).sin() * 5.0, (k * 1.7).cos() * 5.0 - 5.0);
            }
            on = true;
        }
        on |= self.wake.ease(dt, 1.0, 0.5);
        on |= self.vis.to(dt, if i.hide { 0.0 } else { 1.0 }, 26.0, 1.0, 0.003);
        on |= self.merge.ease(dt, 0.0, 0.46);

        // --- DeskBot: thinking eyes circle each other, connecting ones hop
        let think = i.bot == 2;
        on |= self.orbit.to(dt, if think { 1.0 } else { 0.0 }, 12.0, 1.0, 0.003);
        if think {
            self.turn = if i.still { 0.6 } else { (self.turn + dt * 4.4) % std::f32::consts::TAU };
            on |= !i.still;
        } else if self.turn != 0.0 {
            // on to the end of the round, so each eye comes home
            self.turn += dt * 9.0;
            if self.turn >= std::f32::consts::TAU || i.still || self.orbit.x < 0.01 {
                self.turn = 0.0;
            }
            on = true;
        }
        // no answer for a while: they wait without moving (and without frames)
        let hop = i.bot == 4 && self.since < 12.0 && !i.still;
        on |= hop | self.bounce.to(dt, if hop { 1.0 } else { 0.0 }, 9.0, 1.0, 0.003);
        on |= self.bars.to(dt, if talking { 1.0 } else { 0.0 }, 15.0, 0.72, 0.003);
        if hop || self.bounce.x > 0.0 || (self.bars.x > 0.0 && self.quiet < 1.2) {
            self.phase = (self.phase + dt) % 600.0;
            on |= self.bars.x == 0.0 || self.quiet < 1.2;
        }
        if i.still {
            self.phase = 0.4;
        }

        // --- one eye does something else for a moment
        if i.clock {
            self.digits.clone_from(&i.time);
        }
        // one after the other: the next starts from the eyes
        let (ck, hd, pk) = (self.clock.x != 0.0, self.hud.x != 0.0, self.peek.x != 0.0);
        on |= self.clock.ease(dt, if i.clock && !hd && !pk { 1.0 } else { 0.0 }, 0.46);
        on |= self.hud.ease(dt, if i.hud.is_some() && !ck && !pk { 1.0 } else { 0.0 }, 0.32);
        if let Some(v) = i.hud {
            if self.hud.x < 0.02 {
                self.hud_v.x = v;
            }
            on |= self.hud_v.to(dt, v, 24.0, 0.8, 0.001);
        }
        on |= self.peek.ease(dt, if i.peek && !ck && !hd { 1.0 } else { 0.0 }, 0.44);
        // the next one's turn has just come
        on |= (ck || hd || pk) && self.clock.x == 0.0 && self.hud.x == 0.0 && self.peek.x == 0.0;

        // --- the small things beside the eyes: gone before a new one comes
        let quiet_home = !i.hide && self.p.x < 0.02 && !i.clock && i.hud.is_none() && !i.peek && !think;
        let want = if quiet_home { x.ext } else { 0 };
        if self.ext != want && self.ext_s.x < 0.02 {
            self.ext = want;
            self.ext_s = Spring::default();
        }
        on |= self.ext_s.to(dt, if self.ext == want && want != 0 { 1.0 } else { 0.0 }, 20.0, 0.62, 0.003) || self.ext != want;
        let want = if !i.hide && self.p.x < 0.02 && !i.clock { i.dot } else { 0 };
        if self.dot != want && self.dot_s.x < 0.02 {
            self.dot = want;
        }
        on |= self.dot_s.to(dt, if self.dot == want && want != 0 { 1.0 } else { 0.0 }, 18.0, 0.7, 0.003) || self.dot != want;
        on
    }

    // ---- where things are ------------------------------------------------

    fn ew(i: &Input) -> f32 {
        (i.w.min(i.h) * 0.2).min(96.0)
    }
    fn cy(i: &Input) -> f32 {
        // the middle of the eyes
        (i.h - i.inset) * 0.44
    }

    /// an eye as it is now, with its shapes
    fn eye(&self, n: usize, i: &Input) -> (Piece, f32) {
        let e = &self.eyes[n];
        let (ew, eh) = (Self::ew(i), Self::ew(i) * 1.43);
        let side = if n == 0 { -1.0 } else { 1.0 };
        let s = (e.s.x * (1.0 + 0.07 * self.beat.x)).max(0.05);
        // shut quickly, open a little slower
        let b = self.blink;
        let lid = if b >= 1.0 { 1.0 } else if b < 0.36 { 1.0 - 0.95 * smooth(b / 0.36) } else { 0.05 + 0.95 * smooth((b - 0.36) / 0.64) };
        let lid = (lid * self.wake.x.max(0.04)).max(0.04);
        let mut w = ew * s;
        let mut h = (eh * s * e.o.x * lid).max(6.0);
        let mut x = i.w / 2.0 + side * ew * 0.86 + self.look[0].x + self.drift.0;
        let mut y = Self::cy(i) + eh * e.y.x + self.look[1].x + self.drift.1 - 12.0 * self.beat.x;
        // a side look: the nearer eye grows a little, the farther shrinks (depth)
        let depth = 1.0 + side * (self.look[0].x / 24.0).clamp(-1.0, 1.0) * 0.07;
        w *= depth * self.vis.x;
        h *= depth * self.vis.x;
        // the volume stays: shut it spreads, moving it stretches the way it goes
        w *= 1.0 + 0.16 * (1.0 - lid);
        let (vx, vy) = ((self.look[0].v.abs() * 0.0011).min(0.2), (self.look[1].v.abs() * 0.0011).min(0.2));
        w *= (1.0 + vx) / (1.0 + vy);
        h *= (1.0 + vy) / (1.0 + vx);
        let swell = self.skin.x * 0.085 * side;
        w *= 1.0 + swell;
        h /= 1.0 + swell;
        // over the sound bars the eyes grow upwards only
        y -= (y + h / 2.0 - Self::cy(i) - eh / 2.0).max(0.0) * self.bars.x.clamp(0.0, 1.0);
        let mut r = w.min(h) * 0.34;
        // an app's window came back as one pill
        let m = self.merge.x;
        if m != 0.0 {
            let full = ew * 1.72 + ew;
            w = mix(w, full, m);
            h = mix(h, eh, m);
            x = mix(x, i.w / 2.0, m);
            y = mix(y, Self::cy(i), m);
            r = mix(r, 20.0, m);
        }
        let o = self.orbit.x;
        if o > 0.0 {
            let (sn, cs) = self.turn.sin_cos();
            let rr = ew * 0.62;
            x = mix(x, i.w / 2.0 + side * rr * cs, o);
            y = mix(y, Self::cy(i) + side * rr * sn, o);
            let d = ew * (0.62 + 0.12 * side * sn);
            w = mix(w, d, o);
            h = mix(h, d, o);
            r = mix(r, d / 2.0, o);
        }
        if self.bounce.x > 0.0 {
            y += self.bounce.x * 13.0 * (self.phase * 6.2 + if n == 0 { 0.0 } else { 1.9 }).sin();
        }
        let mut p = Piece { c: (x, y), b: (w / 2.0, h / 2.0), r: r.min(w / 2.0).min(h / 2.0), rot: e.t.x.to_radians() * (1.0 - o), ..Default::default() };
        // the two strongest shapes. A third (changed again half way) takes its
        // share from both: they trade places without a jump
        let mut best = [(0u8, 0.0f32); 3];
        for (c, s) in e.sh.iter().enumerate().skip(1) {
            let v = s.x.clamp(0.0, 1.0);
            if v > best[0].1 {
                best = [(c as u8, v), best[0], best[1]];
            } else if v > best[1].1 {
                best = [best[0], (c as u8, v), best[1]];
            } else if v > best[2].1 {
                best[2] = (c as u8, v);
            }
        }
        best[0].1 -= best[2].1;
        best[1].1 -= best[2].1;
        // half way between two shapes it is a drop: lower and wider
        let own = (1.0 - best[0].1 - best[1].1).max(0.0);
        let q = 1.0 - own * own - best[0].1 * best[0].1 - best[1].1 * best[1].1;
        let (fw, fh) = (1.0 + 0.22 * q, 1.0 - 0.3 * q);
        p.b = (p.b.0 * fw, p.b.1 * fh);
        p.r = (p.r * (1.0 + 0.8 * q)).min(p.b.0).min(p.b.1);
        let k = (1.0 - o) * (1.0 - m.clamp(0.0, 1.0));
        p.s = [(best[0].0, best[0].1 * k), (best[1].0, best[1].1 * k)];
        let g = (ew * s * depth * self.vis.x / 2.0).max(0.1);
        // a blink closes a drawn eye too; a wide open one stays round
        p.g = (g * fw, (g * lid * mix(1.0, e.o.x, 0.4) * fh).max(4.0));
        p.wave = self.skin.x * ew * 0.014 * self.vis.x * lid;
        // close together they touch like drops
        p.k = ew * 0.42 * (o * 0.8 + 4.0 * m * (1.0 - m)).clamp(0.0, 1.0);
        (p, lid)
    }

    /// where a piece goes: the first places of the surface it becomes. The
    /// numbers are those of the real surfaces in ui/morph.slint
    fn target(j: usize, m: i32, i: &Input) -> R {
        const PAD: f32 = 20.0;
        const TOP: f32 = 64.0;
        let fw = i.w - 2.0 * PAD;
        // too few things for eight pieces: both eyes share them
        let wrap = |n: usize| if n == 0 { 0 } else { j % n };
        match m {
            1 => {
                // a list: the icons of the first eight rows in sight
                let n = if i.w > i.h { 2 } else { 1 };
                let first = (i.scroll / 64.0).ceil().max(0.0);
                let k = if i.apps == 0 { j } else { wrap(i.apps.min(8)) };
                R { x: PAD + (k % n) as f32 * fw / n as f32, y: TOP + 74.0 + ((k / n) as f32 + first) * 64.0 - i.scroll, w: 44.0, h: 44.0, r: 14.7, line: 0.0 }
            }
            2 => {
                // a phone on its side: the sliders left, the toggles right
                let wide = i.w > i.h && i.h < 700.0;
                let lw = if wide { (fw - 24.0) * 0.36 } else { fw };
                if j < 2 {
                    return R { x: PAD, y: TOP + 70.0 + j as f32 * 76.0, w: (lw * i.sliders[j]).max(60.0), h: 60.0, r: 30.0, line: 0.0 };
                }
                let k = j - 2;
                let k = if i.toggles.is_empty() { k } else { k % i.toggles.len() };
                let (n, x, y, w) = if wide { (4, PAD + lw + 24.0, TOP, fw - lw - 24.0) } else { (3, PAD, TOP + 236.0, fw) };
                let tw = (w - 12.0 * (n - 1) as f32) / n as f32;
                let on = i.toggles.get(k).copied().unwrap_or(true);
                R { x: x + (k % n) as f32 * (tw + 12.0), y: y + (k / n) as f32 * 84.0, w: tw, h: 72.0, r: 36.0, line: if on { 0.0 } else { 1.5 } }
            }
            3 if i.recents > 0 => {
                let (w, h) = (i.w * 0.62, (i.h - i.inset) * 0.58);
                let c = wrap(i.recents.min(2)) as f32;
                R { x: (i.w - w) / 2.0 + c * (w + 18.0), y: TOP + 70.0, w, h, r: 28.0, line: 2.0 }
            }
            4 if i.notifs > 0 => {
                let k = wrap(i.notifs.min(5)) as f32;
                R { x: PAD, y: TOP + 70.0 + k * 92.0, w: fw, h: 80.0, r: 40.0, line: 0.0 }
            }
            // every piece flows into one field
            5 => R { x: PAD, y: TOP + 150.0, w: fw, h: 64.0, r: 32.0, line: 0.0 },
            // DeskBot's console: the left eye becomes the lines of the
            // command, the right one the button that runs it
            6 if j < 4 => R { x: PAD, y: TOP + 96.0, w: fw, h: i.panel.max(64.0), r: 28.0, line: if i.panel_line { 1.5 } else { 0.0 } },
            6 => R { x: i.w / 2.0 + 6.0, y: i.h - i.inset - 104.0, w: i.w / 2.0 - PAD - 6.0, h: 64.0, r: 32.0, line: if i.panel_line { 1.5 } else { 0.0 } },
            // nothing there: a short line over the words
            _ => R { x: i.w / 2.0 - 24.0, y: TOP + 62.0, w: 48.0, h: 6.0, r: 3.0, line: 0.0 },
        }
    }

    /// The pieces of this frame, in logical pixels
    pub fn layers(&self, i: &Input) -> Vec<Layer> {
        const WHITE: [f32; 4] = [1.0; 4];
        let mut out = Vec::with_capacity(5);
        let (ew, eh, cy, mx) = (Self::ew(i), Self::ew(i) * 1.43, Self::cy(i), i.w / 2.0);
        let eyes = [self.eye(0, i), self.eye(1, i)];
        let p = if self.mode == 0 { 0.0 } else { self.p.x.clamp(0.0, 1.0) };
        if p == 0.0 && self.vis.x < 0.02 {
            return out;
        }

        if p > 0.0 {
            // the real surface covers the pieces at the end
            if p < 0.95 {
                let mut l = Layer { col: WHITE, p: Vec::with_capacity(MAXP) };
                for j in 0..8 {
                    let a = eyes[j / 4].0;
                    // the outer pieces leave first, like a drop that is pulled
                    let late = (j % 4) as f32 * 0.055 + (j / 4) as f32 * 0.02;
                    let t = lands(p * 1.3 - late);
                    let b = Self::target(j, self.mode, i);
                    let from = R { x: a.c.0 - a.b.0, y: a.c.1 - a.b.1, w: a.b.0 * 2.0, h: a.b.1 * 2.0, r: a.r, line: 0.0 };
                    // not straight there: each eye's drops swing out a little
                    let to = b.piece();
                    let (dx, dy) = (to.c.0 - a.c.0, to.c.1 - a.c.1);
                    let far = dx.hypot(dy).max(1.0);
                    let side = if j < 4 { -1.0 } else { 1.0 } * if dy < 0.0 { -1.0 } else { 1.0 };
                    let bow = |t: f32| (std::f32::consts::PI * t).sin().max(0.0) * (far * 0.1).min(34.0) * side;
                    let on_way = |t: f32| (mix(a.c.0, to.c.0, t) - dy / far * bow(t), mix(a.c.1, to.c.1, t) + dx / far * bow(t));
                    let mut q = mixr(from, b, t).piece();
                    q.c = on_way(t);
                    // slimmer on the way: drops, not one big blot. On an icon
                    // it soaks in, whatever the shape of the icons
                    let mut z = 1.0 - 0.36 * (std::f32::consts::PI * t).sin().max(0.0);
                    if self.mode == 1 {
                        z *= 1.0 - 0.45 * smooth((p - 0.72) / 0.2);
                    }
                    q.b = (q.b.0 * z, q.b.1 * z);
                    q.r *= z;
                    q.rot = a.rot * (1.0 - t);
                    let g = (1.0 - t * 3.5).max(0.0);
                    q.s = [(a.s[0].0, a.s[0].1 * g), (a.s[1].0, a.s[1].1 * g)];
                    q.g = a.g;
                    // they cling to each other while they part
                    q.k = ew * 0.85 * (std::f32::consts::PI * (t / 0.86).min(1.0)).sin().max(0.0);
                    if b.line > 0.0 {
                        // cards open into outlines early: no big white flash
                        let (from, over) = if self.mode == 3 { (0.0, 0.5) } else { (0.7, 0.28) };
                        if self.mode == 3 {
                            q.k = 0.0;
                        }
                        if t > from {
                            q.line = mix(q.b.0.min(q.b.1), b.line, smooth((t - from) / over));
                        }
                    }
                    let flight = (std::f32::consts::PI * t).sin().max(0.0);
                    if self.mode != 3 {
                        // on the way a drop is round
                        q.r = mix(q.r, q.b.0.min(q.b.1), (flight * 1.5).min(1.0));
                        q.wave = a.wave * (1.0 - t * 4.0).max(0.0);
                    }
                    let thin = q.b.0.min(q.b.1);
                    let line = q.line;
                    let head = q.c;
                    l.p.push(q);
                    // what it leaves behind follows as a smaller drop: a neck
                    // between them, it tears, and is caught up again
                    let t2 = lands(p * 1.3 - late - 0.15);
                    let c = on_way(t2);
                    let apart = (c.0 - head.0).hypot(c.1 - head.1);
                    if self.mode != 3 && line == 0.0 && apart > 0.5 {
                        let fade = if b.line > 0.0 { 1.0 - smooth((t - 0.35) / 0.3) } else { 1.0 - smooth((t - 0.8) / 0.2) };
                        let rr = thin.min(ew * 0.4) * 0.7 * fade * (apart / 30.0).min(1.0);
                        if rr > 0.3 {
                            l.p.push(Piece { c, b: (rr, rr), r: rr, k: (apart * 1.4).min(ew * 0.8), ..Default::default() });
                        }
                    }
                }
                out.push(l);
            }
            return out;
        }

        let (ck, hd, pk) = (self.clock.x.clamp(0.0, 1.1), self.hud.x.clamp(0.0, 1.1), self.peek.x.clamp(0.0, 1.1));
        let mut l = Layer { col: WHITE, p: Vec::with_capacity(MAXP) };
        if ck > 0.0 {
            // two digits pour out of each eye
            let cap = eh * 0.52;
            let digits: Vec<(usize, char)> = self.digits.chars().enumerate().collect();
            let adv = |c: char| c.to_digit(10).map_or(0.42, |d| ADV[d as usize]) * cap;
            let total: f32 = digits.iter().map(|d| adv(d.1)).sum();
            let colon = self.digits.find(':').unwrap_or(2);
            let mut x = mx - total / 2.0;
            for (n, c) in digits.into_iter().take(8) {
                let w = adv(c);
                let cx = x + w / 2.0;
                x += w;
                let Some(d) = c.to_digit(10) else {
                    for s in [-1.0, 1.0] {
                        let r = cap * 0.085 * ck;
                        l.p.push(Piece { c: (cx, cy + s * cap * 0.2), b: (r, r), r, ..Default::default() });
                    }
                    continue;
                };
                let a = eyes[usize::from(n > colon)].0;
                // one after the other, the outer ones first
                let order = if n < colon { n } else { 4 - n.min(4) };
                let ck = smooth(ck * 1.24 - order as f32 * 0.2);
                let g = smooth(ck * 1.3 - 0.3);
                l.p.push(Piece {
                    c: (mix(a.c.0, cx, ck), mix(a.c.1, cy, ck)),
                    b: (mix(a.b.0, w * 0.38, ck), mix(a.b.1, cap / 2.0, ck)),
                    r: mix(a.r, w * 0.3, ck),
                    rot: a.rot * (1.0 - ck),
                    line: 0.0,
                    s: [(a.s[0].0, a.s[0].1 * (1.0 - g)), (DIGIT0 + d as u8, g)],
                    g: (mix(a.g.0, cap / 2.0, ck), mix(a.g.1, cap / 2.0, ck)),
                    k: ew * 1.3 * (ck * (1.0 - ck)).max(0.0),
                    wave: a.wave * (1.0 - ck * 4.0).max(0.0),
                });
            }
        } else if hd > 0.0 {
            // the left eye is the level, the right one the track around it
            let (w, h) = (i.w - 96.0, 56.0);
            let bx = |q: Piece| R { x: q.c.0 - q.b.0, y: q.c.1 - q.b.1, w: q.b.0 * 2.0, h: q.b.1 * 2.0, r: q.r, line: 0.0 };
            let v = self.hud_v.x.clamp(0.0, 1.0);
            let to = [
                R { x: 48.0, y: cy - h / 2.0, w: h + (w - h) * v, h, r: h / 2.0, line: 0.0 },
                R { x: 48.0, y: cy - h / 2.0, w, h, r: h / 2.0, line: 2.0 },
            ];
            for n in 0..2 {
                let a = eyes[n].0;
                let mut q = mixr(bx(a), to[n], hd).piece();
                q.rot = a.rot * (1.0 - hd).max(0.0);
                q.wave = a.wave * (1.0 - hd * 4.0).max(0.0);
                let g = (1.0 - hd * 2.5).max(0.0);
                q.s = [(a.s[0].0, a.s[0].1 * g), (a.s[1].0, a.s[1].1 * g)];
                q.g = a.g;
                if n == 1 && hd > 0.3 {
                    q.line = mix(q.b.0.min(q.b.1), 2.0, smooth((hd - 0.3) / 0.5));
                }
                l.p.push(q);
            }
        } else if pk > 0.0 {
            // the left eye reads the message the right one became
            let bx = |q: Piece| R { x: q.c.0 - q.b.0, y: q.c.1 - q.b.1, w: q.b.0 * 2.0, h: q.b.1 * 2.0, r: q.r, line: 0.0 };
            let to = [
                R { x: 20.0, y: cy - 21.0, w: 28.0, h: 42.0 * eyes[0].1, r: 10.0, line: 0.0 },
                R { x: 60.0, y: cy - 40.0, w: i.w - 80.0, h: 80.0, r: 40.0, line: 0.0 },
            ];
            for n in 0..2 {
                let a = eyes[n].0;
                let mut q = mixr(bx(a), to[n], pk).piece();
                let g = (1.0 - pk * 2.5).max(0.0);
                q.rot = a.rot * (1.0 - pk).max(0.0);
                q.s = [(a.s[0].0, a.s[0].1 * g), (a.s[1].0, a.s[1].1 * g)];
                q.g = a.g;
                q.k = ew * 1.3 * (pk * (1.0 - pk)).max(0.0);
                q.wave = a.wave * (1.0 - pk * 4.0).max(0.0);
                l.p.push(q);
            }
        } else {
            let tail = (self.trail[0].x - self.look[0].x, self.trail[1].x - self.look[1].x);
            let long = tail.0.hypot(tail.1);
            for (q, _) in eyes {
                l.p.push(q);
                // a look: the drop goes first, the rest of it follows
                let own = (1.0 - q.s[0].1 - q.s[1].1).max(0.0);
                if long > 0.2 && own > 0.05 && self.orbit.x < 0.01 && self.merge.x < 0.01 {
                    let k = 0.8 * own;
                    l.p.push(Piece { c: (q.c.0 + tail.0 * 1.7, q.c.1 + tail.1 * 1.7), b: (q.b.0 * k, q.b.1 * k), r: q.r * k, rot: q.rot, k: (long * 2.4).min(ew * 0.5), ..Default::default() });
                }
            }
            let b = self.bars.x;
            if b > 0.0 {
                // the sound bars drip out of the eyes
                let u = i.w.min(i.h) / 240.0;
                let lv = self.level.sqrt();
                let t = self.phase;
                let calm = (1.0 - self.quiet).clamp(0.0, 1.0);
                for n in 0..9 {
                    let k = n as f32 - 4.0;
                    let fall = 1.0 - k * k / 25.0;
                    let hh = if self.bot == 1 {
                        4.0 * calm * (0.5 + 0.5 * (t * 3.0 - k * 0.8).sin()) + 22.0 * lv * (0.6 + 0.4 * (t * 11.0 + k * 2.3).sin())
                    } else {
                        26.0 * lv * (0.55 + 0.45 * (t * 9.0 + k * 1.7).sin()) * (0.7 + 0.3 * (t * 5.3 + k * k).sin())
                    };
                    let q = &eyes[usize::from(k > 0.0)].0;
                    let from = (if n == 4 { mx } else { q.c.0 + k.signum() * (k.abs() - 2.5) * ew * 0.12 }, if n == 4 { cy + eh * 0.7 } else { q.c.1 + q.b.1 * 0.7 });
                    let to = (mx + k * 13.0 * u, cy + eh / 2.0 + 58.0);
                    let r = 3.2 * u * b.clamp(0.0, 1.1);
                    // (clear of the eyes above and of the dot below)
                    let h = (r + (1.5 + hh * fall * 0.8) * u * b.clamp(0.0, 1.0)).min(46.0);
                    l.p.push(Piece { c: (mix(from.0, to.0, b), mix(from.1, to.1, b)), b: (r, h), r, k: ew * 0.5 * (b * (1.0 - b)).max(0.0) * 2.8, ..Default::default() });
                }
            }
        }
        out.push(l);

        // --- beside the eyes
        let x = self.ext_s.x.max(0.0);
        if self.ext != 0 && x > 0.0 {
            let (le, re) = (mx - ew * 1.36 + self.drift.0, mx + ew * 0.36 + self.drift.0);
            let top = cy - eh / 2.0 + self.drift.1;
            let dot = |x0: f32, y0: f32, w: f32, h: f32| Piece { c: (x0 + w / 2.0, y0 + h / 2.0), b: (w / 2.0 * x, h / 2.0 * x), r: w.min(h) / 2.0 * x, ..Default::default() };
            let sign = |c: u8, x0: f32, y0: f32, g: f32| Piece { c: (x0, y0 + (1.0 - x) * g), b: (0.0, 0.0), s: [(c, 1.0), (0, 0.0)], g: (g * x, g * x), ..Default::default() };
            const BLUE: [f32; 4] = [0.54, 0.706, 1.0, 1.0];
            let (col, p) = match self.ext {
                // it falls out of the eye and hangs
                1 => (BLUE, vec![Piece { s: [(13, 1.0), (0, 0.0)], g: (15.0 * x, 15.0 * x), ..dot(le + ew * 0.18, top + eh * (0.62 + 0.42 * x), 14.0, 24.0) }]),
                2 => ([0.6, 0.6, 0.6, 1.0], vec![sign(ZED, re + ew + 14.0, top - 6.0, 13.0), sign(ZED, re + ew + 36.0, top - 30.0, 18.0)]),
                3 => ([0.8, 0.38, 0.51, 1.0], vec![dot(le - 4.0, top + eh * 1.05, ew * 0.5, 10.0), dot(re + ew * 0.54, top + eh * 1.05, ew * 0.5, 10.0)]),
                4 => (BLUE, vec![sign(13, re + ew + 18.0, top + 4.0, 12.0)]),
                5 => (WHITE, vec![sign(QUESTION, re + ew + 22.0, top - 22.0, 22.0)]),
                6 => (WHITE, vec![sign(BANG, re + ew + 18.0, top - 22.0, 22.0)]),
                _ => (WHITE, vec![sign(SPARKLE, re + ew + 14.0, top - 20.0, 15.0), sign(SPARKLE, re + ew + 32.0, top + 4.0, 8.0)]),
            };
            out.push(Layer { col, p });
        }
        let d = self.dot_s.x.max(0.0);
        if self.dot != 0 && d > 0.0 {
            // colour only for meaning
            let col = match self.dot {
                1 => [0.239, 0.863, 0.518, 1.0],
                2 => [1.0, 0.329, 0.286, 1.0],
                _ => [1.0, 0.702, 0.0, 1.0],
            };
            let y = cy + eh / 2.0 + if i.bot > 0 { 105.0 } else { 53.0 };
            out.push(Layer { col, p: vec![Piece { c: (mx + self.drift.0, y), b: (5.0 * d, 5.0 * d), r: 5.0 * d, ..Default::default() }] });
        }
        out
    }
}

// ---- a pixel ---------------------------------------------------------------

type Box4 = (f32, f32, f32, f32);

fn grow(o: Box4, b: Box4) -> Box4 {
    (o.0.min(b.0), o.1.min(b.1), o.2.max(b.2), o.3.max(b.3))
}

/// The box of one piece, in pixels
fn bound(q: &Piece, s: f32) -> Box4 {
    let g = if q.s[0].1 + q.s[1].1 > 0.0 { 1.35 } else { 0.0 };
    let (mut w, mut h) = (q.b.0.max(q.g.0 * g), q.b.1.max(q.g.1 * g));
    if q.rot != 0.0 {
        let (sn, cs) = q.rot.sin_cos();
        (w, h) = (w * cs.abs() + h * sn.abs(), w * sn.abs() + h * cs.abs());
    }
    let m = q.k * 0.5 + q.wave.abs() * 1.6 + 2.0 / s;
    ((q.c.0 - w - m) * s, (q.c.1 - h - m) * s, (q.c.0 + w + m) * s, (q.c.1 + h + m) * s)
}

/// The layer in parts too far from each other to flow together, each with
/// its box: only what is around the drops is shaded, not all between them
fn groups(l: &Layer, s: f32) -> Vec<(Vec<Piece>, Box4)> {
    let k = l.p.iter().map(|q| q.k).fold(0.0, f32::max) * s;
    let mut out: Vec<(Vec<Piece>, Box4)> = Vec::with_capacity(8);
    for q in l.p.iter().take(MAXP) {
        let mut one = (vec![*q], bound(q, s));
        // whatever it touches becomes one with it, until nothing more does
        // (the order of the pieces inside stays: they blend one by one)
        loop {
            let Some(n) = out.iter().position(|(_, b)| {
                let o = one.1;
                o.0 - k < b.2 + k && b.0 - k < o.2 + k && o.1 - k < b.3 + k && b.1 - k < o.3 + k
            }) else { break };
            let mut g = out.remove(n);
            g.1 = grow(g.1, one.1);
            g.0.append(&mut one.0);
            one = g;
        }
        out.push(one);
    }
    out
}

/// How much of the pixel at (x, y) a layer covers; s: pixels per logical
/// pixel. The same as the shader below, for screens without a GPU
fn ink(l: &[Piece], x: f32, y: f32, s: f32) -> f32 {
    let mut d = 1e5f32;
    let mut ring = 0f32;
    for q in l {
        let (sn, cs) = q.rot.sin_cos();
        let (px, py) = (x - q.c.0 * s, y - q.c.1 * s);
        let (px, py) = (cs * px + sn * py, cs * py - sn * px);
        let r = q.r * s;
        let (ax, ay) = (px.abs() - q.b.0 * s + r, py.abs() - q.b.1 * s + r);
        let mut e = ax.max(0.0).hypot(ay.max(0.0)) + ax.max(ay).min(0.0) - r;
        let w = q.s[0].1 + q.s[1].1;
        if w > 0.0 {
            let (gx, gy) = (q.g.0 * s, q.g.1 * s);
            e *= 1.0 - w.min(1.0);
            for (c, v) in q.s {
                if v > 0.0 {
                    e += v * cell(c, px / gx * 0.5, py / gy * 0.5) * 2.0 * gx.min(gy);
                }
            }
        }
        if q.wave != 0.0 {
            let l = px.hypot(py).max(1.0);
            let (u, v) = (px / l, py / l);
            let inside = (l / (0.6 * q.b.0.max(q.b.1) * s).max(1.0)).min(1.0);
            e -= q.wave * s * inside * (u * (u * u - 3.0 * v * v) + 0.6 * (1.0 - 8.0 * u * u * v * v));
        }
        if q.line > 0.0 {
            ring = ring.max((0.5 - e).min(0.5 + e + q.line * s).clamp(0.0, 1.0));
        } else {
            let k = (q.k * s).max(0.001);
            let h = (k - (d - e).abs()).max(0.0) / k;
            d = d.min(e) - h * h * h * k / 6.0;
        }
    }
    (0.5 - d).clamp(0.0, 1.0).max(ring)
}

fn cell(c: u8, x: f32, y: f32) -> f32 {
    let at = |v: f32| ((v * (64.0 / 96.0)).clamp(-0.49, 0.49) + 0.5) * CELL as f32 - 0.5;
    let (u, v) = (at(x).max(0.0), at(y).max(0.0));
    let (x0, y0) = (u as usize, v as usize);
    let (x1, y1) = ((x0 + 1).min(CELL - 1), (y0 + 1).min(CELL - 1));
    let (ox, oy) = (c as usize % COLS * CELL, c as usize / COLS * CELL);
    let t = |x: usize, y: usize| ATLAS[(oy + y) * COLS * CELL + ox + x] as f32;
    let (fx, fy) = (u - x0 as f32, v - y0 as f32);
    let m = mix(mix(t(x0, y0), t(x1, y0), fx), mix(t(x0, y1), t(x1, y1), fx), fy) / 255.0;
    // beyond the cell the distance goes on
    (0.5 - m) * 0.5 + (x.abs() - 0.735).max(0.0).hypot((y.abs() - 0.735).max(0.0))
}

/// Draw on the CPU: opaque RGBA over black, only the box with something in
/// it. Returns its place (x, y, w, h) in pixels
pub fn raster(layers: &[Layer], s: f32, w: usize, h: usize, buf: &mut Vec<u8>) -> (usize, usize, usize, usize) {
    let mut o = (f32::MAX, f32::MAX, 0f32, 0f32);
    let parts: Vec<_> = layers.iter().flat_map(|l| groups(l, s).into_iter().map(|g| (l.col, g.0, g.1))).collect();
    for b in &parts {
        o = grow(o, b.2);
    }
    let (x0, y0) = (o.0.max(0.0) as usize, o.1.max(0.0) as usize);
    let (x1, y1) = ((o.2.max(0.0) as usize + 1).min(w), (o.3.max(0.0) as usize + 1).min(h));
    if x1 <= x0 || y1 <= y0 {
        return (0, 0, 0, 0);
    }
    let (bw, bh) = (x1 - x0, y1 - y0);
    buf.clear();
    buf.resize(bw * bh * 4, 0);
    for p in buf.chunks_exact_mut(4) {
        p[3] = 255;
    }
    for (col, l, b) in &parts {
        for y in (b.1.max(0.0) as usize).max(y0)..(b.3.max(0.0) as usize + 1).min(y1) {
            for x in (b.0.max(0.0) as usize).max(x0)..(b.2.max(0.0) as usize + 1).min(x1) {
                let a = ink(l, x as f32 + 0.5, y as f32 + 0.5, s) * col[3];
                if a > 0.0 {
                    let q = ((y - y0) * bw + x - x0) * 4;
                    for c in 0..3 {
                        buf[q + c] = mix(buf[q + c] as f32, col[c] * 255.0, a) as u8;
                    }
                }
            }
        }
    }
    (x0, y0, bw, bh)
}

// ---- the GPU ----------------------------------------------------------------

use std::ffi::{c_char, c_void, CStr};

macro_rules! gl {
    ($($n:ident($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Gl { $($n: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Gl {
            unsafe fn load(get: &dyn Fn(&CStr) -> *const c_void) -> Option<Gl> {
                Some(Gl { $($n: {
                    let p = get(CStr::from_bytes_with_nul(concat!(stringify!($n), "\0").as_bytes()).ok()?);
                    if p.is_null() { return None; }
                    std::mem::transmute::<*const c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(p)
                },)* })
            }
        }
    };
}
gl! {
    glCreateShader(u32) -> u32;
    glShaderSource(u32, i32, *const *const c_char, *const i32);
    glCompileShader(u32);
    glGetShaderiv(u32, u32, *mut i32);
    glGetShaderInfoLog(u32, i32, *mut i32, *mut c_char);
    glCreateProgram() -> u32;
    glAttachShader(u32, u32);
    glBindAttribLocation(u32, u32, *const c_char);
    glLinkProgram(u32);
    glGetProgramiv(u32, u32, *mut i32);
    glUseProgram(u32);
    glGetUniformLocation(u32, *const c_char) -> i32;
    glUniform1i(i32, i32);
    glUniform4f(i32, f32, f32, f32, f32);
    glUniform4fv(i32, i32, *const f32);
    glGenBuffers(i32, *mut u32);
    glBindBuffer(u32, u32);
    glBufferData(u32, isize, *const c_void, u32);
    glEnableVertexAttribArray(u32);
    glVertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
    glDrawArrays(u32, i32, i32);
    glGenTextures(i32, *mut u32);
    glActiveTexture(u32);
    glBindTexture(u32, u32);
    glTexParameteri(u32, u32, i32);
    glTexImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glPixelStorei(u32, i32);
    glEnable(u32);
    glDisable(u32);
    glBlendFunc(u32, u32);
    glViewport(i32, i32, i32, i32);
}

const VS: &CStr = c"attribute vec2 a; varying highp vec2 p; uniform highp vec4 box, rot; uniform highp vec4 sur;
void main(){
  p = mix(box.xy, box.zw, a);
  highp vec2 q = p + rot.zw;
  q = vec2(rot.x*q.x - rot.y*q.y, rot.y*q.x + rot.x*q.y);
  gl_Position = vec4(q.x/sur.x*2.0-1.0, 1.0-q.y/sur.y*2.0, 0.0, 1.0);
}";

/// the same as `ink`
const FS: &CStr = c"precision highp float;
varying vec2 p;
uniform sampler2D at;
uniform int n;
uniform vec4 col;
uniform vec4 bx[16], pr[16], sh[16], gl[16];
float cell(float c, vec2 q){
  vec2 o = vec2(mod(c, 8.0), floor(c / 8.0));
  return (0.5 - texture2D(at, (o + clamp(q * 0.6666667, -0.49, 0.49) + 0.5) / vec2(8.0, 6.0)).r) * 0.5
    + length(max(abs(q) - 0.735, 0.0));
}
void main(){
  float d = 1e5, ring = 0.0;
  for (int i = 0; i < 16; i++) {
    if (i >= n) break;
    vec2 q = p - bx[i].xy;
    q = vec2(pr[i].y*q.x + pr[i].z*q.y, pr[i].y*q.y - pr[i].z*q.x);
    float r = pr[i].x;
    vec2 a = abs(q) - bx[i].zw + r;
    float e = length(max(a, 0.0)) + min(max(a.x, a.y), 0.0) - r;
    float w = sh[i].y + sh[i].w;
    if (w > 0.0) {
      vec2 g = q / gl[i].xy * 0.5;
      float z = 2.0 * min(gl[i].x, gl[i].y);
      e *= 1.0 - min(w, 1.0);
      if (sh[i].y > 0.0) e += sh[i].y * z * cell(sh[i].x, g);
      if (sh[i].w > 0.0) e += sh[i].w * z * cell(sh[i].z, g);
    }
    if (gl[i].w != 0.0) {
      float l = max(length(q), 1.0);
      vec2 u = q / l, v = u * u;
      e -= gl[i].w * min(l / max(0.6 * max(bx[i].z, bx[i].w), 1.0), 1.0) * (u.x * (v.x - 3.0 * v.y) + 0.6 - 4.8 * v.x * v.y);
    }
    if (pr[i].w > 0.0) ring = max(ring, clamp(min(0.5 - e, 0.5 + e + pr[i].w), 0.0, 1.0));
    else {
      float k = max(gl[i].z, 0.001);
      float h = max(k - abs(d - e), 0.0) / k;
      d = min(d, e) - h*h*h*k*0.1666667;
    }
  }
  float ink = max(clamp(0.5 - d, 0.0, 1.0), ring) * col.a;
  gl_FragColor = vec4(col.rgb * ink, ink);
}";

pub struct Gpu {
    gl: Gl,
    prog: u32,
    vbo: u32,
    tex: u32,
    u: [i32; 10],
}

impl Gpu {
    /// In the current GL context (OpenGL ES 2 or later)
    pub fn new(get: &dyn Fn(&CStr) -> *const c_void) -> Result<Gpu, String> {
        unsafe {
            let g = Gl::load(get).ok_or("a GL function is missing")?;
            let sh = |kind: u32, src: &CStr| -> Result<u32, String> {
                let s = (g.glCreateShader)(kind);
                (g.glShaderSource)(s, 1, &src.as_ptr(), std::ptr::null());
                (g.glCompileShader)(s);
                let mut ok = 0;
                (g.glGetShaderiv)(s, 0x8B81, &mut ok);
                if ok == 0 {
                    let mut b = [0u8; 1024];
                    let mut n = 0;
                    (g.glGetShaderInfoLog)(s, 1024, &mut n, b.as_mut_ptr().cast());
                    return Err(String::from_utf8_lossy(&b[..n.clamp(0, 1024) as usize]).into_owned());
                }
                Ok(s)
            };
            let (vs, fs) = (sh(0x8B31, VS)?, sh(0x8B30, FS)?);
            let prog = (g.glCreateProgram)();
            (g.glAttachShader)(prog, vs);
            (g.glAttachShader)(prog, fs);
            (g.glBindAttribLocation)(prog, 0, c"a".as_ptr());
            (g.glLinkProgram)(prog);
            let mut ok = 0;
            (g.glGetProgramiv)(prog, 0x8B82, &mut ok);
            if ok == 0 {
                return Err("link".into());
            }
            let names = [c"box", c"rot", c"sur", c"at", c"n", c"col", c"bx", c"pr", c"sh", c"gl"];
            let u = names.map(|n| (g.glGetUniformLocation)(prog, n.as_ptr()));
            let mut vbo = 0;
            (g.glGenBuffers)(1, &mut vbo);
            (g.glBindBuffer)(0x8892, vbo);
            let quad: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
            (g.glBufferData)(0x8892, 32, quad.as_ptr().cast(), 0x88E4);
            // the shapes, once
            let mut tex = 0;
            (g.glGenTextures)(1, &mut tex);
            (g.glActiveTexture)(0x84C0);
            (g.glBindTexture)(0x0DE1, tex);
            for (k, v) in [(0x2801, 0x2601), (0x2800, 0x2601), (0x2802, 0x812F), (0x2803, 0x812F)] {
                (g.glTexParameteri)(0x0DE1, k, v);
            }
            (g.glPixelStorei)(0x0CF5, 1);
            (g.glTexImage2D)(0x0DE1, 0, 0x1909, (COLS * CELL) as i32, (ROWS * CELL) as i32, 0, 0x1909, 0x1401, ATLAS.as_ptr().cast());
            (g.glPixelStorei)(0x0CF5, 4);
            Ok(Gpu { gl: g, prog, vbo, tex, u })
        }
    }

    /// s: pixels per logical pixel; (sw, sh): the surface; turn: the
    /// picture's rotation on it (0, 90, 180, 270 degrees). Only the boxes
    /// with something in them are shaded
    pub fn draw(&self, layers: &[Layer], s: f32, (sw, sh): (f32, f32), turn: u32) {
        let g = &self.gl;
        let u = &self.u;
        let (c, sn, tx, ty) = match turn {
            90 => (0.0, 1.0, 0.0, -sw),
            180 => (-1.0, 0.0, -sw, -sh),
            270 => (0.0, -1.0, -sh, 0.0),
            _ => (1.0, 0.0, 0.0, 0.0),
        };
        let (vw, vh) = if turn % 180 == 90 { (sh, sw) } else { (sw, sh) };
        unsafe {
            (g.glViewport)(0, 0, sw as i32, sh as i32);
            (g.glDisable)(0x0B44); // CULL_FACE
            (g.glEnable)(0x0BE2);
            (g.glBlendFunc)(1, 0x0303); // ONE, ONE_MINUS_SRC_ALPHA
            (g.glUseProgram)(self.prog);
            (g.glActiveTexture)(0x84C0);
            (g.glBindTexture)(0x0DE1, self.tex);
            (g.glBindBuffer)(0x8892, self.vbo);
            (g.glEnableVertexAttribArray)(0);
            (g.glVertexAttribPointer)(0, 2, 0x1406, 0, 0, std::ptr::null());
            (g.glUniform1i)(u[3], 0);
            (g.glUniform4f)(u[1], c, sn, tx, ty);
            (g.glUniform4f)(u[2], sw, sh, 0.0, 0.0);
            for (l, (p, b)) in layers.iter().flat_map(|l| groups(l, s).into_iter().map(move |g| (l, g))) {
                let b = (b.0.max(0.0), b.1.max(0.0), b.2.min(vw), b.3.min(vh));
                if b.2 <= b.0 || b.3 <= b.1 {
                    continue;
                }
                let n = p.len().min(MAXP);
                let mut a = [[0f32; 4 * MAXP]; 4];
                for (i, q) in p.iter().take(n).enumerate() {
                    let (sn, cs) = q.rot.sin_cos();
                    let v = [
                        [q.c.0 * s, q.c.1 * s, q.b.0 * s, q.b.1 * s],
                        [q.r * s, cs, sn, q.line * s],
                        [q.s[0].0 as f32, q.s[0].1, q.s[1].0 as f32, q.s[1].1],
                        [(q.g.0 * s).max(0.01), (q.g.1 * s).max(0.01), q.k * s, q.wave * s],
                    ];
                    for k in 0..4 {
                        a[k][i * 4..i * 4 + 4].copy_from_slice(&v[k]);
                    }
                }
                (g.glUniform4f)(u[0], b.0.floor(), b.1.floor(), b.2.ceil(), b.3.ceil());
                (g.glUniform1i)(u[4], n as i32);
                (g.glUniform4f)(u[5], l.col[0], l.col[1], l.col[2], l.col[3]);
                for k in 0..4 {
                    (g.glUniform4fv)(u[6 + k], n as i32, a[k].as_ptr());
                }
                (g.glDrawArrays)(5, 0, 4);
            }
            (g.glBindBuffer)(0x8892, 0);
            (g.glBindTexture)(0x0DE1, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Input {
        Input { w: 432.0, h: 936.0, time: "20:47".into(), sliders: [0.6, 0.4], toggles: vec![true, false, true, false, false, true], apps: 20, recents: 3, notifs: 2, panel: 180.0, ..Default::default() }
    }
    /// frames until nothing moves; panics if it never rests
    fn rest(e: &mut Engine, i: &Input) -> usize {
        for n in 0..1200 {
            if !e.step(1.0 / 60.0, i) {
                return n;
            }
        }
        panic!("never at rest (expr {})", i.expr);
    }

    #[test]
    fn controls_fit_the_screen() {
        for (w, h) in [(432.0, 936.0), (936.0, 432.0), (1280.0, 800.0)] {
            let i = Input { w, h, toggles: vec![true; 15], ..home() };
            for j in 0..17 {
                let r = Engine::target(j, 2, &i);
                assert!(r.x >= 0.0 && r.x + r.w <= w && r.y + r.h <= h, "piece {j} leaves {w}x{h}");
            }
            // DeskBot's console: the command stays clear of its buttons
            let i = Input { panel: h - 160.0 - 124.0, ..i };
            let (a, b) = (Engine::target(0, 6, &i), Engine::target(4, 6, &i));
            assert!(a.x + a.w <= w && a.y + a.h < b.y && b.y + b.h < h && b.x + b.w <= w);
        }
    }

    #[test]
    fn names() {
        assert_eq!(EXPR[44].name, "charging");
        assert_eq!(emotion("happy"), 1);
        assert_eq!(emotion("Thinking"), 15);
        assert_eq!(emotion("love"), 4);
        assert_eq!(emotion("???"), 0);
        // every shape is used by an expression
        for s in 1..=SHAPES as u8 {
            assert!(EXPR.iter().any(|e| e.sh.contains(&s)), "shape {s}");
        }
    }

    #[test]
    fn everything_comes_to_rest() {
        let mut e = Engine::default();
        for x in 0..EXPR.len() as i32 {
            let n = rest(&mut e, &Input { expr: x, ..home() });
            assert!(n < 90, "expression {x}: {n} frames");
        }
        for (what, i) in [
            ("clock", Input { clock: true, ..home() }),
            ("hud", Input { hud: Some(0.4), ..home() }),
            ("peek", Input { peek: true, ..home() }),
            ("listening in silence", Input { bot: 1, ..home() }),
            ("home", home()),
        ] {
            assert!(rest(&mut e, &i) < 200, "{what}");
        }
        // thinking goes on, and ends when the answer comes
        let i = Input { bot: 2, ..home() };
        assert!((0..300).all(|_| e.step(1.0 / 60.0, &i)));
        assert!(rest(&mut e, &home()) < 120);
        e.blink();
        // (the skin swings a little after it)
        assert!(rest(&mut e, &home()) < 60);
        // and a still home asks for no frame at all
        assert!((0..100).all(|_| !e.step(1.0 / 60.0, &home())));
    }

    /// however loud the voice is, the eyes and the sound bars stay apart
    #[test]
    fn eyes_clear_of_the_bars() {
        for bot in [1, 3] {
            for expr in [emotion("listening"), emotion("surprised"), 0] {
                let mut e = Engine::default();
                let i = Input { bot, expr, ..home() };
                for k in 0..240 {
                    e.voice(1.0);
                    e.step(1.0 / 60.0, &i);
                    if k < 90 {
                        continue;
                    }
                    let l = &e.layers(&i)[0].p;
                    let eyes = l[..2].iter().map(|p| p.c.1 + p.b.1).fold(0.0, f32::max);
                    let bars = l[2..].iter().map(|p| p.c.1 - p.b.1).fold(f32::MAX, f32::min);
                    assert!(l.len() == 11 && eyes + 4.0 < bars, "bot {bot} expr {expr}: eyes to {eyes}, bars from {bars}");
                }
            }
        }
    }

    /// without animation: there at once, then one frame to show it and rest
    #[test]
    fn eco() {
        let mut e = Engine::default();
        for i in [
            Input { expr: 4, ..home() },
            Input { clock: true, ..home() },
            Input { bot: 2, ..home() },
            Input { bot: 4, ..home() },
            Input { mode: 2, open: true, ..home() },
            home(),
        ] {
            let i = Input { still: true, ..i };
            assert!(e.step(1.0 / 60.0, &i), "the change is drawn");
            assert!(rest(&mut e, &i) < 5);
        }
        assert_eq!((e.p.x, e.clock.x), (0.0, 0.0));
    }

    /// drawn in parts, a frame is what it is drawn whole
    #[test]
    fn parts_are_the_whole() {
        for m in 1..=6 {
            for n in 1..20 {
                let i = Input { mode: m, open: true, drag: Some(n as f32 / 20.0), ..home() };
                let mut e = Engine::default();
                e.step(1.0 / 60.0, &i);
                for l in e.layers(&i) {
                    assert!(l.p.len() <= MAXP);
                    let parts = groups(&l, 0.5);
                    for y in (0..468).step_by(3) {
                        for x in (0..216).step_by(3) {
                            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                            let whole = ink(&l.p, x, y, 0.5);
                            let part = parts.iter().filter(|g| x > g.1.0 && x < g.1.2 && y > g.1.1 && y < g.1.3).map(|g| ink(&g.0, x, y, 0.5)).fold(0.0, f32::max);
                            assert!((whole - part).abs() < 0.02, "surface {m} at {n}: {whole} {part} ({x}, {y})");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn eases_in_and_out() {
        let mut p = Spring::default();
        let mut way = vec![0.0];
        while p.ease(1.0 / 120.0, 1.0, 0.44) { way.push(p.x); }
        let step: Vec<f32> = way.windows(2).map(|w| w[1] - w[0]).collect();
        let most = step.iter().cloned().fold(0.0, f32::max);
        assert!(step.iter().all(|s| *s >= 0.0) && *way.last().unwrap() == 1.0);
        assert!(step[1] < most * 0.1 && step[step.len() - 2] < most * 0.1, "{step:?}");
        // let go by a fast finger: no stop, and not past the end
        let mut p = Spring { x: 0.5, v: 9.0, ..Spring::default() };
        p.ease(1.0 / 120.0, 1.0, 0.44);
        assert!(p.x > 0.56, "{}", p.x);
        while p.ease(1.0 / 120.0, 1.0, 0.44) { assert!(p.x <= 1.0001, "{}", p.x); }
    }

    #[test]
    fn the_finger_s_speed_goes_on() {
        let mut e = Engine::default();
        for n in 0..10 {
            e.step(1.0 / 60.0, &Input { mode: 1, open: true, drag: Some(n as f32 * 0.04), ..home() });
        }
        let (x, v) = (e.p.x, e.p.v);
        assert!((v - 2.4).abs() < 0.4, "{v}");
        e.step(1.0 / 60.0, &Input { mode: 1, open: true, ..home() });
        // no stop and no jump at the moment of letting go
        assert!(e.p.x - x > 0.03 && e.p.x - x < 0.09, "{}", e.p.x - x);
        rest(&mut e, &Input { mode: 1, open: true, ..home() });
        assert_eq!(e.p.x, 1.0);
        // caught again half way
        let i = Input { mode: 1, ..home() };
        for _ in 0..5 {
            e.step(1.0 / 60.0, &i);
        }
        assert!(e.p.x > 0.05 && e.p.x < 1.0);
        rest(&mut e, &i);
        assert_eq!((e.p.x, e.mode), (0.0, 0));
    }

    fn area(e: &Engine, i: &Input, buf: &mut Vec<u8>) -> f32 {
        let b = raster(&e.layers(i), 0.3, 130, 281, buf);
        buf.chunks_exact(4).take(b.2 * b.3).map(|p| p[1] as f32 / 255.0).sum::<f32>()
    }

    /// Nothing may jump: with very short steps a flowing change is tiny, a
    /// jump stays as it is
    fn flows(e: &mut Engine, i: Input, ms: usize, what: &str) {
        let mut buf = Vec::new();
        let mut last = area(e, &i, &mut buf);
        for n in 0..ms * 960 / 1000 {
            e.step(1.0 / 960.0, &i);
            let a = area(e, &i, &mut buf);
            let d = (a - last).abs() / (110.0 + a.max(last));
            assert!(d < 0.05, "{what}, step {n}: {last} to {a}");
            last = a;
        }
    }

    /// every expression into the next, changed again half way
    fn expressions(from: usize, to: usize) {
        let mut e = Engine::default();
        for x in from..to {
            flows(&mut e, Input { expr: x as i32, ..home() }, 120, EXPR[x].name);
        }
    }
    #[test]
    fn no_jumps_1() {
        expressions(0, 22);
    }
    #[test]
    fn no_jumps_2() {
        expressions(21, 44);
    }
    #[test]
    fn no_jumps_3() {
        expressions(43, EXPR.len());
    }

    #[test]
    fn no_jumps_between_uses() {
        let mut e = Engine::default();
        flows(&mut e, Input { clock: true, ..home() }, 500, "clock");
        flows(&mut e, home(), 500, "clock off");
        flows(&mut e, Input { peek: true, ..home() }, 500, "peek");
        flows(&mut e, home(), 500, "peek off");
        flows(&mut e, Input { hud: Some(0.5), ..home() }, 500, "hud");
        flows(&mut e, home(), 500, "hud off");
        flows(&mut e, Input { bot: 3, ..home() }, 500, "bars");
        flows(&mut e, Input { bot: 2, ..home() }, 500, "thinking");
        flows(&mut e, home(), 700, "answered");
        // straight from one to the other
        flows(&mut e, Input { clock: true, ..home() }, 400, "clock again");
        flows(&mut e, Input { hud: Some(0.5), ..home() }, 1000, "clock to hud");
        assert!(e.hud.x > 0.9 && e.clock.x == 0.0);
        flows(&mut e, Input { peek: true, ..home() }, 1000, "hud to peek");
        assert!(e.peek.x > 0.9 && e.hud.x == 0.0);
        flows(&mut e, home(), 500, "and home");
        e.from_app();
        flows(&mut e, home(), 500, "from an app");
    }

    #[test]
    fn no_jumps_under_the_finger() {
        let mut buf = Vec::new();
        for m in 1..=6 {
            let mut e = Engine::default();
            let mut last = None;
            // up to where the real surface has taken over
            for n in 0..379 {
                let i = Input { mode: m, open: true, drag: Some(n as f32 / 400.0), ..home() };
                e.step(1.0 / 960.0, &i);
                let a = area(&e, &i, &mut buf);
                if let Some(l) = last.replace(a) {
                    // (outlines are thinner than a pixel at this scale)
                    let most = if m == 3 { 0.13 } else { 0.07 };
                    assert!((a - l).abs() / (110.0 + a.max(l)) < most, "surface {m} at {n}: {l} to {a}");
                }
            }
        }
    }
}
