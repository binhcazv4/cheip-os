//! MORPH OS: the two eyes as the home. Saves its two options, carries
//! DeskBot's face lines (DeskBot runs as its own app and borrows the eyes
//! through /run/cheip-morph.sock), and turns system events into short
//! expressions. Nothing here runs while the screen is off.
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;

use slint::ComponentHandle;

use crate::controller::{self, Shared};
use crate::morph_engine::{raster, Engine, Gpu, Input};
use crate::{AppWindow, MorphG, Shell, Sys};

const SOCK: &str = "/run/cheip-morph.sock";

static BOT: Mutex<Option<std::os::unix::net::UnixStream>> = Mutex::new(None);

fn pref(key: &str) -> Option<String> {
    controller::shared().and_then(|st| st.borrow().store.data.prefs.get(key).cloned())
}

fn save(key: &str, v: &str) {
    if let Some(st) = controller::shared() {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.store.data.prefs.insert(key.into(), v.into());
            s.store.save();
        }
    }
}

pub use crate::morph_engine::emotion;

fn apply(ui: &AppWindow, line: &str) {
    let m = ui.global::<MorphG>();
    let s = line.trim();
    match s {
        "READY" => m.set_bot_state(0),
        "LISTENING" => m.set_bot_state(1),
        "DANG NGHI" => m.set_bot_state(2),
        "SPEAKING" => m.set_bot_state(3),
        "KHONG NGHE RO" => m.set_bot_state(5),
        _ if s.starts_with("ERROR") => m.set_bot_state(5),
        _ if s.starts_with("@LVL ") => {
            let v = s[5..].trim().parse::<f32>().unwrap_or(0.0) / 100.0;
            ENGINE.with(|e| e.borrow_mut().e.voice(v));
            kick(ui);
        }
        _ if s.starts_with("@EMO ") => m.set_emo(emotion(&s[5..])),
        _ if s.starts_with("@ACT ") => {
            let k = match &s[5..] {
                "shake" => 23,
                // stroked: hearts, or a paw
                "pet" => if m.get_ping() % 3 == 2 { 62 } else { 4 },
                "up" => 8,
                _ => return,
            };
            m.set_ping_emo(k);
            m.set_ping(m.get_ping() + 1);
        }
        "@BYE" => {
            m.set_pass_open(false);
            m.set_bot_active(false);
        }
        "@PASSEND" => m.set_pass_open(false),
        _ if s.starts_with("@PASS") => {
            m.set_pass_prompt(s[5..].trim().into());
            m.set_pass_open(true);
        }
        // DeskBot's other lines: connecting, an activation code
        _ if !s.starts_with('@') && !s.is_empty() => m.set_bot_state(4),
        _ => {}
    }
}

/// The computer's desktop notifications (DeskBot's PC link on the phone
/// writes "NOTE<TAB>app<TAB>summary<TAB>body" lines here): each becomes a
/// notification, so the eyes react and it waits in the notifications surface
#[cfg(not(target_arch = "wasm32"))]
const NOTE_SOCK: &str = "/run/cheip-pcnote.sock";

#[cfg(not(target_arch = "wasm32"))]
fn serve_notes(ui: slint::Weak<AppWindow>) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let _ = std::fs::remove_file(NOTE_SOCK);
    let Ok(l) = UnixListener::bind(NOTE_SOCK) else { return };
    let _ = std::fs::set_permissions(NOTE_SOCK, std::fs::Permissions::from_mode(0o600));
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let ui = ui.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(c).lines().map_while(Result::ok) {
                    let mut f = line.split('\t');
                    if f.next() != Some("NOTE") {
                        continue;
                    }
                    let (app, sum, body) = (f.next().unwrap_or("").to_string(), f.next().unwrap_or("").to_string(), f.next().unwrap_or("").to_string());
                    let u = ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let (Some(ui), Some(st)) = (u.upgrade(), crate::controller::shared()) else { return };
                        let Ok(mut st) = st.try_borrow_mut() else { return };
                        let chat = ["telegram", "discord", "yapfast", "messenger", "zalo", "signal", "slack", "whatsapp"]
                            .iter().any(|c| app.to_lowercase().contains(c));
                        let title = if app.is_empty() { "PC".to_string() } else { format!("PC · {app}") };
                        let text = match (sum.is_empty(), body.is_empty()) {
                            (false, false) => format!("{sum}: {body}"),
                            (false, true) => sum,
                            _ => body,
                        };
                        crate::controller::post(&ui, &mut st, if chat { "pc-chat" } else { "pc" }, &title, &text, crate::feedback::Sound::Notification);
                    });
                }
            });
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn serve(ui: slint::Weak<AppWindow>) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let _ = std::fs::remove_file(SOCK);
    let Ok(l) = UnixListener::bind(SOCK) else { return };
    let _ = std::fs::set_permissions(SOCK, std::fs::Permissions::from_mode(0o600));
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            if let Ok(w) = c.try_clone() {
                *BOT.lock().unwrap() = Some(w);
            }
            let u = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = u.upgrade() {
                    let m = ui.global::<MorphG>();
                    m.set_bot_state(4);
                    m.set_emo(0);
                    m.set_bot_active(true);
                }
            });
            for line in BufReader::new(c).lines().map_while(Result::ok) {
                let u = ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = u.upgrade() {
                        apply(&ui, &line);
                    }
                });
            }
            *BOT.lock().unwrap() = None;
            let u = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = u.upgrade() {
                    let m = ui.global::<MorphG>();
                    m.set_bot_active(false);
                    m.set_pass_open(false);
                }
            });
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn serve(_ui: slint::Weak<AppWindow>) {}

// ---- the eyes: morph_engine.rs under the interface ------------------------
//
// The GPU draws them right before Slint draws its frame (they are under it).
// After a frame the engine moves on by the time that passed and asks for the
// next one; once it is at rest nothing asks, and nothing is drawn.

struct Eyes {
    e: Engine,
    gpu: Option<Gpu>,
    /// None: not tried yet
    gl: Option<bool>,
    active: bool,
    last: Option<web_time::Instant>,
    shown: bool,
    // for the trace: frames since the last rest, the longest, when it began
    frames: u32,
    worst: f32,
    began: Option<web_time::Instant>,
    /// no GPU: a timer in place of the frames
    timer: Option<slint::Timer>,
    buf: Vec<u8>,
}

thread_local! {
    static ENGINE: RefCell<Eyes> = RefCell::new(Eyes {
        e: Engine::default(), gpu: None, gl: None, active: false, last: None, shown: false,
        frames: 0, worst: 0.0, began: None, timer: None, buf: Vec::new(),
    });
}

/// what the engine needs to know, from the interface
fn input(ui: &AppWindow) -> Input {
    use slint::Model;
    let (m, sys, shell) = (ui.global::<MorphG>(), ui.global::<Sys>(), ui.global::<Shell>());
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let volume = if sys.get_output_available() { sys.get_output_volume() } else if sys.get_media_active() { sys.get_media_volume() } else { sys.get_volume() };
    let surface = m.get_surface();
    Input {
        w: size.width,
        h: size.height,
        inset: 0.0,
        still: m.get_still(),
        expr: m.get_expr(),
        look: (m.get_look_x(), m.get_look_y()),
        mode: surface,
        drag: m.get_dragging().then(|| m.get_p()),
        open: m.get_open(),
        hide: m.get_hide(),
        bot: if m.get_bot_active() { m.get_bot_state() } else { 0 },
        beat: m.get_beat(),
        clock: m.get_clock(),
        time: sys.get_time().to_string(),
        hud: m.get_hud().then_some(volume),
        peek: m.get_peek(),
        dot: if m.get_clock() {
            0
        } else if sys.get_charging() {
            1
        } else if sys.get_has_battery() && sys.get_battery() <= 15 {
            2
        } else if sys.get_notifications().row_count() > 0 {
            3
        } else {
            0
        },
        sliders: [sys.get_brightness(), volume],
        toggles: if surface == 2 { sys.get_toggles().iter().map(|t| t.on).collect() } else { Vec::new() },
        apps: shell.get_apps().row_count(),
        scroll: m.get_scroll(),
        recents: shell.get_recents().row_count(),
        notifs: sys.get_notifications().row_count(),
    }
}

/// something the eyes show has changed: draw until they rest again
pub fn kick(ui: &AppWindow) {
    if !ui.global::<MorphG>().get_shown() {
        return;
    }
    let gpu = ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        if !e.active {
            e.active = true;
            e.last = None;
            e.frames = 0;
            e.worst = 0.0;
            e.began = Some(web_time::Instant::now());
        }
        e.gl == Some(true) || (e.gl.is_none() && NOTIFIER.with(|n| n.get()))
    });
    if gpu {
        ui.window().request_redraw();
        return;
    }
    // drawn by the CPU, 60 times a second while something moves
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        if e.timer.as_ref().is_some_and(|t| t.running()) {
            return;
        }
        let t = slint::Timer::default();
        let w = ui.as_weak();
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(16), move || {
            let Some(ui) = w.upgrade() else { return };
            let going = advance(&ui, 1.0 / 60.0);
            paint(&ui);
            if !going {
                ENGINE.with(|e| {
                    if let Some(t) = &e.borrow().timer {
                        t.stop();
                    }
                });
            }
        });
        e.timer = Some(t);
    });
}

thread_local! {
    static NOTIFIER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// the renderer tells before and after its frames (ctl_wl::start)
pub fn notifier(installed: bool) {
    NOTIFIER.with(|n| n.set(installed));
}

/// before Slint draws: the window is cleared, the eyes go on it
pub fn before_frame(api: &slint::GraphicsAPI) {
    let Some(ui) = controller::ui_handle() else { return };
    if !ui.global::<MorphG>().get_shown() || ENGINE.with(|e| e.borrow().gl == Some(false)) {
        return;
    }
    let i = input(&ui);
    let failed = ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        if e.gl.is_none() {
            let r = match api {
                slint::GraphicsAPI::NativeOpenGL { get_proc_address } => Gpu::new(get_proc_address),
                _ => Err("no OpenGL".into()),
            };
            match r {
                Ok(g) => {
                    e.gpu = Some(g);
                    e.gl = Some(true);
                    eprintln!("morph: the GPU draws the eyes");
                }
                Err(x) => {
                    e.gl = Some(false);
                    eprintln!("morph: the CPU draws the eyes ({x})");
                    return true;
                }
            }
        }
        if let Some(g) = &e.gpu {
            #[cfg(feature = "device")]
            let turn = i_slint_backend_linuxkms::rotation_degrees();
            #[cfg(not(feature = "device"))]
            let turn = 0;
            let (w, h) = (ui.window().size().width as f32, ui.window().size().height as f32);
            let surface = if turn % 180 == 90 { (h, w) } else { (w, h) };
            g.draw(&e.e.layers(&i), ui.window().scale_factor(), surface, turn);
        }
        false
    });
    if failed {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = w.upgrade() {
                ui.global::<MorphG>().set_gl(false);
                kick(&ui);
            }
        });
    }
}

/// after a frame: on to the next one, if anything still moves
pub fn after_frame() {
    let Some(ui) = controller::ui_handle() else { return };
    if ENGINE.with(|e| !e.borrow().active || e.borrow().gl != Some(true)) {
        return;
    }
    let dt = ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        let now = web_time::Instant::now();
        // whole refreshes: a frame that woke up late by a millisecond is
        // still shown one refresh after the last
        let hz = refresh_hz();
        let real = e.last.map_or(1.0 / hz, |l| now.duration_since(l).as_secs_f32());
        if e.last.is_some() {
            e.worst = e.worst.max(real);
        }
        e.last = Some(now);
        e.frames += 1;
        (real * hz).round().max(1.0) / hz
    });
    if advance(&ui, dt) {
        ui.window().request_redraw();
    }
}

fn refresh_hz() -> f32 {
    #[cfg(feature = "device")]
    return i_slint_backend_linuxkms::panel_refresh_hz() as f32;
    #[cfg(not(feature = "device"))]
    60.0
}

/// The engine moves on; the interface over it hears where it is. False: at rest
fn advance(ui: &AppWindow, dt: f32) -> bool {
    let m = ui.global::<MorphG>();
    let i = input(ui);
    let shown = m.get_shown();
    let (going, p, mode, clock, hud, peek) = ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        let going = shown && e.e.step(dt, &i);
        e.active = going;
        (going, e.e.p.x, e.e.mode, e.e.clock.x, e.e.hud.x, e.e.peek.x)
    });
    // (only what changed: a set property is a redraw)
    if i.drag.is_none() && m.get_p() != p {
        m.set_p(p);
    }
    if i.drag.is_none() && mode == 0 && i.mode != 0 && !i.open {
        m.set_surface(0);
    }
    if m.get_clock_p() != clock {
        m.set_clock_p(clock);
    }
    if m.get_hud_p() != hud {
        m.set_hud_p(hud);
    }
    if m.get_peek_p() != peek {
        m.set_peek_p(peek);
    }
    if !going {
        trace_rest();
    }
    going
}

/// on-device tests: how smooth the last movement was
fn trace_rest() {
    if !std::path::Path::new("/run/cheip-morph.trace").exists() {
        return;
    }
    let (n, worst, ms) = ENGINE.with(|e| {
        let e = e.borrow();
        (e.frames, e.worst * 1000.0, e.began.map_or(0, |b| b.elapsed().as_millis()))
    });
    trace(&format!("rest: {n} frames in {ms} ms, longest {worst:.1} ms"));
}

fn trace(t: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/run/cheip-morph.log") {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = writeln!(f, "{ms} {t}");
    }
}

/// the eyes as a picture, for screens without a GPU
fn paint(ui: &AppWindow) {
    let m = ui.global::<MorphG>();
    let i = input(ui);
    let s = ui.window().scale_factor();
    let size = ui.window().size();
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        let l = e.e.layers(&i);
        let mut buf = std::mem::take(&mut e.buf);
        let (x, y, w, h) = raster(&l, s, size.width as usize, size.height as usize, &mut buf);
        if w > 0 && h > 0 {
            m.set_frame(slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&buf, w as u32, h as u32)));
        }
        m.set_frame_x(x as f32 / s);
        m.set_frame_y(y as f32 / s);
        m.set_frame_w(w as f32 / s);
        m.set_frame_h(h as f32 / s);
        e.buf = buf;
    });
}

thread_local! {
    /// ends the level or the message the eyes show
    static HUD_END: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static PEEK_END: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// the eyes are on the screen, nothing open over them
fn at_home(ui: &AppWindow) -> bool {
    let (m, shell) = (ui.global::<MorphG>(), ui.global::<Shell>());
    m.get_active() && m.get_shown() && m.get_surface() == 0 && !shell.get_app_open() && !shell.get_screen_off()
}

/// a volume key: at home the eyes show the level
pub fn volume_key(ui: &AppWindow) {
    if !at_home(ui) {
        return;
    }
    let m = ui.global::<MorphG>();
    ui.global::<Shell>().set_volume_hud(false);
    m.set_peek(false);
    m.set_hud(true);
    kick(ui);
    let t = slint::Timer::default();
    t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(1500), || {
        if let Some(ui) = controller::ui_handle() {
            ui.global::<MorphG>().set_hud(false);
            kick(&ui);
        }
    });
    HUD_END.with(|h| *h.borrow_mut() = Some(t));
}

/// A new notification: at home one eye becomes it for a moment. False: show
/// the banner as elsewhere
pub fn peek(ui: &AppWindow, n: &crate::NotifItem) -> bool {
    if !at_home(ui) || ui.global::<crate::Phone>().get_incoming() || ui.global::<MorphG>().get_pass_open() {
        return false;
    }
    let m = ui.global::<MorphG>();
    m.set_hud(false);
    m.set_clock(false);
    m.set_peek_item(n.clone());
    m.set_peek(true);
    kick(ui);
    let t = slint::Timer::default();
    t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(4600), || {
        if let Some(ui) = controller::ui_handle() {
            ui.global::<MorphG>().set_peek(false);
            kick(&ui);
        }
    });
    PEEK_END.with(|h| *h.borrow_mut() = Some(t));
    true
}

/// (screenshots) the voice is this loud now
pub fn test_voice(ui: &AppWindow, v: f32) {
    ENGINE.with(|e| e.borrow_mut().e.voice(v));
    kick(ui);
}

fn wire_eyes(ui: &AppWindow) {
    let m = ui.global::<MorphG>();
    m.set_gl(NOTIFIER.with(|n| n.get()));
    let on = |f: fn(&AppWindow)| {
        let w = ui.as_weak();
        move || {
            if let Some(ui) = w.upgrade() {
                f(&ui);
            }
        }
    };
    m.on_kick(on(kick));
    m.on_blink(on(|ui| {
        ENGINE.with(|e| e.borrow_mut().e.blink());
        kick(ui);
    }));
    m.on_from_app(on(|ui| {
        ENGINE.with(|e| e.borrow_mut().e.from_app());
        kick(ui);
    }));
    m.on_showing(on(|ui| {
        let shown = ui.global::<MorphG>().get_shown();
        ENGINE.with(|e| {
            let mut e = e.borrow_mut();
            if shown == e.shown {
                return;
            }
            e.shown = shown;
            e.active = false;
            e.e.reset();
            if shown && !ui.global::<Shell>().get_app_open() {
                e.e.wake();
            }
        });
        let m = ui.global::<MorphG>();
        if !shown {
            m.set_p(0.0);
            m.set_clock_p(0.0);
            m.set_peek(false);
            m.set_peek_p(0.0);
            m.set_hud(false);
            m.set_hud_p(0.0);
        }
        kick(ui);
    }));
    // the finger lets go: where the movement is heading decides
    m.on_heading(|was_open| {
        ENGINE.with(|e| {
            let p = e.borrow().e.p;
            let to = p.x + p.v * 0.14;
            to > if was_open { 0.7 } else { 0.32 }
        })
    });
}

/// what the eyes last saw of the system, to react to changes
#[derive(Default)]
struct Seen {
    notifs: usize,
    wifi: Option<bool>,
    charging: Option<bool>,
    full: bool,
    tick: u32,
}

pub fn wire(ui: &AppWindow, _st: &Shared) {
    let m = ui.global::<MorphG>();
    // on by default in the Arch session (V50S); the classic home stays one tap away
    let on = match pref("morph").as_deref() {
        Some(v) => v == "1",
        None => ui.global::<Sys>().get_arch_session() || std::env::var_os("CHEIP_MORPH").is_some(),
    };
    m.set_active(on);
    m.set_eco(pref("morph_eco").as_deref() == Some("1"));
    m.on_set_active({
        let w = ui.as_weak();
        move |v| {
            save("morph", if v { "1" } else { "0" });
            if let Some(ui) = w.upgrade() {
                ui.global::<MorphG>().set_active(v);
            }
        }
    });
    m.on_set_eco({
        let w = ui.as_weak();
        move |v| {
            save("morph_eco", if v { "1" } else { "0" });
            if let Some(ui) = w.upgrade() {
                ui.global::<MorphG>().set_eco(v);
            }
        }
    });
    m.on_bot_touch(|s| {
        if let Some(c) = BOT.lock().unwrap().as_mut() {
            let _ = writeln!(c, "{s}");
        }
    });
    // DeskBot is its own app: start it with these eyes as its face, or stop it
    m.on_open_deskbot(|| {
        std::thread::spawn(|| {
            let _ = std::process::Command::new("/usr/bin/deskbot-v50s").arg("--morph-toggle").status();
        });
    });
    m.on_trace(|t| {
        if std::path::Path::new("/run/cheip-morph.trace").exists() {
            trace(&t);
        }
    });
    wire_eyes(ui);
    serve(ui.as_weak());
    #[cfg(not(target_arch = "wasm32"))]
    serve_notes(ui.as_weak());

    // system events become short expressions; a cheap look every 3 s,
    // nothing at all with the screen off
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Seen::default()));
    let t = slint::Timer::default();
    let w = ui.as_weak();
    t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(3), move || {
        let Some(ui) = w.upgrade() else { return };
        let m = ui.global::<MorphG>();
        if !m.get_active() || ui.global::<Shell>().get_screen_off() {
            return;
        }
        let sys = ui.global::<Sys>();
        let mut s = seen.borrow_mut();
        let mut react = None;
        let notifs = slint::Model::row_count(&sys.get_notifications());
        if notifs > s.notifs {
            let n = slint::Model::row_data(&sys.get_notifications(), 0);
            let chat = n.is_some_and(|n| matches!(n.app_id.as_str(), "messages" | "novagram" | "mail" | "phone" | "pc-chat"));
            react = Some(if chat { 4 } else { 8 });
        }
        s.notifs = notifs;
        let wifi = sys.get_wifi_connected();
        if s.wifi.is_some_and(|w| w != wifi) {
            react = Some(if wifi { 1 } else { 63 });
        }
        s.wifi = Some(wifi);
        let charging = sys.get_charging();
        if s.charging == Some(false) && charging {
            react = Some(51);
        }
        s.charging = Some(charging);
        let full = charging && sys.get_battery() >= 100;
        if full && !s.full {
            react = Some(25);
        }
        s.full = full;
        // warm phone: once every 30 s, the battery's temperature
        s.tick += 1;
        if s.tick % 10 == 1 {
            let t = std::fs::read_to_string("/sys/class/power_supply/battery/temp")
                .ok()
                .and_then(|v| v.trim().parse::<i32>().ok())
                .unwrap_or(0);
            m.set_hot(t > 430);
        }
        if let Some(k) = react {
            m.set_ping_emo(k);
            m.set_ping(m.get_ping() + 1);
        }
    });
    // the timer lives as long as the shell
    std::mem::forget(t);
}

