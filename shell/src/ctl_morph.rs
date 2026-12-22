//! MORPH OS: the two eyes as the home. Saves its two options, carries
//! DeskBot's face lines (DeskBot runs as its own app and borrows the eyes
//! through /run/cheip-morph.sock), and turns system events into short
//! expressions. Nothing here runs while the screen is off.
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;

use serde_json::{json, Value};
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
        "@ASKEND" => {
            if m.get_con() == 1 {
                m.set_con(0);
            }
        }
        _ if s.starts_with("@ASK ") => ask(ui, &s[5..]),
        _ if s.starts_with("@RUN ") => ran(ui, &s[5..]),
        _ if s.starts_with("@CLD ") => sessions(ui, &s[5..]),
        _ if s.starts_with("@DO ") => {
            let v: Value = serde_json::from_str(&s[4..]).unwrap_or(Value::Null);
            let (ok, r) = match act(ui, &v) {
                Ok(r) => (true, r),
                Err(e) => (false, Value::String(e)),
            };
            bot(&format!("@IN did {}", json!({"id": v["id"], "ok": ok, "r": r})));
        }
        "@BYE" => {
            away(ui);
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

/// (screenshots) what would have gone to DeskBot
#[cfg(not(feature = "device"))]
pub static SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn bot(line: &str) {
    #[cfg(not(feature = "device"))]
    SENT.lock().unwrap().push(line.to_string());
    if let Some(c) = BOT.lock().unwrap().as_mut() {
        let _ = writeln!(c, "{line}");
    }
}

/// DeskBot has gone: nothing of it stays
fn away(ui: &AppWindow) {
    let m = ui.global::<MorphG>();
    m.set_con(0);
    m.set_claude(Default::default());
    m.set_claude_wait(false);
    m.set_claude_line("".into());
}

// ---- DeskBot's console: the eyes become the command it wants to run -------

/// A question. It runs nothing: the answer goes to DeskBot, which asked it
fn ask(ui: &AppWindow, s: &str) {
    let Ok(v) = serde_json::from_str::<Value>(s) else { return };
    let (m, shell) = (ui.global::<MorphG>(), ui.global::<Shell>());
    let t = |k: &str| slint::SharedString::from(v[k].as_str().unwrap_or(""));
    let b = |k: &str| v[k].as_bool() == Some(true);
    let fresh = m.get_con() != 1 || m.get_con_id() != t("id");
    m.set_con_id(t("id"));
    m.set_con_place(t("place"));
    m.set_con_title(t("title"));
    m.set_con_text(t("text"));
    m.set_con_note(t("note"));
    m.set_con_hold(b("hold"));
    m.set_con_edit(b("edit"));
    m.set_con_many(b("many"));
    m.set_con_later(b("later"));
    m.set_con_all(t("all"));
    let opts: Vec<crate::ConOpt> = v["opts"].as_array().into_iter().flatten()
        .map(|o| crate::ConOpt { label: o["label"].as_str().unwrap_or("").into(), note: o["note"].as_str().unwrap_or("").into(), on: false }).collect();
    m.set_con_opts(slint::ModelRc::new(slint::VecModel::from(opts)));
    m.set_con(1);
    // each change starts its short guard against a tap meant for something else
    m.set_con_rev(m.get_con_rev() + 1);
    if shell.get_app_open() && !shell.get_screen_off() {
        if b("later") {
            // Claude can wait: a word, not in the way of the app
            if let (true, Some(st)) = (fresh, controller::shared()) {
                if let Ok(mut st) = st.try_borrow_mut() {
                    controller::post(ui, &mut st, "pc", &t("place"), &t("title"), crate::feedback::Sound::Notification);
                }
            }
        } else {
            shell.invoke_close_app();
        }
    }
    if fresh {
        crate::feedback::vibrate(25);
    }
}

/// a command that runs, or its result
fn ran(ui: &AppWindow, s: &str) {
    let Ok(v) = serde_json::from_str::<Value>(s) else { return };
    let m = ui.global::<MorphG>();
    let t = |k: &str| slint::SharedString::from(v[k].as_str().unwrap_or(""));
    if m.get_con() == 1 {
        return;
    }
    let state = t("state");
    // put away while it ran: the result does not come back by itself
    if m.get_con() != 2 && m.get_con_text() == t("text") && m.get_con_state() == "run" {
        m.set_con_state(state);
        return;
    }
    m.set_con_place(t("place"));
    m.set_con_text(t("text"));
    m.set_con_out(t("out"));
    m.set_con_secs(v["secs"].as_i64().unwrap_or(6).clamp(2, 60) as i32);
    m.set_con_state(state);
    m.set_con(2);
}

/// Claude Code's sessions on the computer
fn sessions(ui: &AppWindow, s: &str) {
    let Ok(v) = serde_json::from_str::<Value>(s) else { return };
    let m = ui.global::<MorphG>();
    let cur = v["cur"].as_str().unwrap_or("");
    let t = |r: &Value, k: &str| slint::SharedString::from(r[k].as_str().unwrap_or(""));
    let mut rows: Vec<crate::ClaudeRow> = v["list"].as_array().into_iter().flatten()
        .map(|r| crate::ClaudeRow { sid: t(r, "sid"), name: t(r, "name"), state: t(r, "state"), detail: t(r, "detail"), text: t(r, "text") }).collect();
    // (the newest comes first over there; here each keeps its place)
    rows.sort_by(|a, b| a.sid.cmp(&b.sid));
    let before: Vec<(slint::SharedString, slint::SharedString)> = slint::Model::iter(&m.get_claude()).map(|r| (r.sid, r.state)).collect();
    for r in &rows {
        if before.iter().any(|b| b.0 == r.sid && b.1 != r.state) && matches!(r.state.as_str(), "done" | "fail") {
            m.set_ping_emo(if r.state == "done" { 1 } else { 10 });
            m.set_ping(m.get_ping() + 1);
        }
    }
    m.set_claude_wait(rows.iter().any(|r| r.state == "wait"));
    m.set_claude_work(rows.iter().any(|r| r.state == "work"));
    // the line under the eyes: who waits, else who works
    let line = rows.iter().find(|r| r.state == "wait").or_else(|| rows.iter().find(|r| r.sid == cur && r.state == "work")).or_else(|| rows.iter().find(|r| r.state == "work"));
    m.set_claude_line(line.map(|r| format!("{} · {}", r.name, r.detail)).unwrap_or_default().into());
    m.set_claude_cur(rows.iter().position(|r| r.sid == cur).unwrap_or(0) as i32);
    m.set_claude(slint::ModelRc::new(slint::VecModel::from(rows)));
}

/// the screen went on or off (DeskBot keeps quiet in the dark)
pub fn screen(on: bool) {
    bot(if on { "@IN light" } else { "@IN dark" });
}

/// three fingers held (or volume down): DeskBot stops everything it started
pub fn stop_key(ui: &AppWindow) {
    let m = ui.global::<MorphG>();
    if !m.get_bot_active() {
        return;
    }
    crate::feedback::vibrate(80);
    bot("@IN stop");
    m.set_ping_emo(63);
    m.set_ping(m.get_ping() + 1);
}

/// what DeskBot may do with the phone itself; the answer goes back to it
fn act(ui: &AppWindow, v: &Value) -> Result<Value, String> {
    use slint::Model;
    let (m, sys, shell) = (ui.global::<MorphG>(), ui.global::<Sys>(), ui.global::<Shell>());
    let name = v["name"].as_str().unwrap_or("").trim().to_lowercase();
    let find = |all: &[(String, String)]| -> Option<String> {
        let low: Vec<(String, String)> = all.iter().map(|a| (a.0.to_lowercase(), a.1.to_lowercase())).collect();
        let i = low.iter().position(|a| a.0 == name || a.1 == name)
            .or_else(|| low.iter().position(|a| a.1.starts_with(&name)))
            .or_else(|| low.iter().position(|a| a.1.contains(&name) || name.contains(&a.1)))?;
        Some(all[i].0.clone())
    };
    let apps = || shell.get_apps().iter().filter(|a| !a.folder).map(|a| (a.id.to_string(), a.name.to_string())).collect::<Vec<_>>();
    let wake = || {
        if shell.get_screen_off() {
            controller::on_key(crate::keys::Key::Power);
        }
    };
    match v["a"].as_str().unwrap_or("") {
        "apps" => Ok(json!(apps().into_iter().map(|a| a.1).collect::<Vec<_>>().join(", "))),
        "open" => {
            let id = if name.is_empty() { None } else { find(&apps()) }.ok_or_else(|| format!("no app {name}"))?;
            wake();
            let again = shell.get_app_open();
            if again {
                shell.invoke_close_app();
            }
            let (w, id2) = (ui.as_weak(), id.clone());
            // over the eyes; an open app leaves first
            slint::Timer::single_shot(std::time::Duration::from_millis(if again { 450 } else { 1 }), move || {
                if let Some(ui) = w.upgrade() {
                    let s = ui.window().size().to_logical(ui.window().scale_factor());
                    ui.global::<MorphG>().set_con(0);
                    ui.global::<Shell>().invoke_open_app(id2.into(), s.width / 2.0 - 30.0, s.height * 0.44 - 30.0, 60.0);
                }
            });
            Ok(json!({"opened": id}))
        }
        "home" => {
            if shell.get_app_open() {
                shell.invoke_close_app();
            }
            m.set_home_req(m.get_home_req() + 1);
            Ok(json!("ok"))
        }
        "screen" => {
            let on = v["on"].as_bool().ok_or("on?")?;
            if on == shell.get_screen_off() {
                controller::on_key(crate::keys::Key::Power);
            }
            Ok(json!({"screen_on": on}))
        }
        "media" => {
            let a = ui.global::<crate::Audio>();
            if !a.get_active() {
                return Err("no music is open".into());
            }
            match v["do"].as_str().unwrap_or("") {
                "play_pause" => a.invoke_toggle(),
                "next" => a.invoke_next(),
                "previous" => a.invoke_prev(),
                _ => {}
            }
            Ok(json!({"title": a.get_title().to_string(), "by": a.get_sub().to_string(), "playing": a.get_playing()}))
        }
        "toggles" => Ok(json!(sys.get_toggles().iter().chain(sys.get_toggles_hidden().iter()).map(|t| format!("{} ({}): {}", t.label, t.id, if t.on { "on" } else { "off" })).collect::<Vec<_>>().join(", "))),
        "toggle" => {
            let on = v["on"].as_bool().ok_or("on?")?;
            let all: Vec<_> = sys.get_toggles().iter().chain(sys.get_toggles_hidden().iter()).collect();
            let id = if name.is_empty() { None } else { find(&all.iter().map(|t| (t.id.to_string(), t.label.to_string())).collect::<Vec<_>>()) }
                .or_else(|| (name.contains("wi") && name.contains("fi")).then(|| "wifi".to_string())).ok_or_else(|| format!("no switch {name}"))?;
            let was = all.iter().find(|t| t.id == id.as_str()).is_some_and(|t| t.on);
            let now = format!("{id} {}", if on { "on" } else { "off" });
            if was == on {
                return Ok(json!({"now": now}));
            }
            sys.invoke_toggle(id.as_str().into());
            Ok(json!({"now": now, "undo": {"a": "toggle", "name": id, "on": was}}))
        }
        "brightness" => {
            let x = v["v"].as_f64().ok_or("v?")?.clamp(0.01, 1.0) as f32;
            let old = sys.get_brightness();
            sys.set_brightness(x);
            sys.invoke_brightness_changed(x);
            Ok(json!({"now": format!("{}%", (x * 100.0).round()), "undo": {"a": "brightness", "v": old}}))
        }
        "alarms" => Ok(json!(ui.global::<crate::Clock>().get_alarms().iter().map(|a| json!({"id": a.id, "time": a.time.to_string(), "label": a.label.to_string(), "days": a.days.to_string(), "on": a.on})).collect::<Vec<_>>())),
        "alarm-add" => {
            let (h, mi) = (v["h"].as_i64().ok_or("h?")? as i32, v["m"].as_i64().unwrap_or(0) as i32);
            let c = ui.global::<crate::Clock>();
            c.invoke_alarm_add(h, mi, v["label"].as_str().unwrap_or("").into());
            let id = c.get_alarms().iter().map(|a| a.id).max().unwrap_or(0);
            Ok(json!({"now": format!("{h:02}:{mi:02}"), "undo": {"a": "alarm-delete", "n": id}}))
        }
        "alarm-delete" => {
            ui.global::<crate::Clock>().invoke_alarm_delete(v["n"].as_i64().ok_or("n?")? as i32);
            Ok(json!({"now": "deleted"}))
        }
        "notifications" => Ok(json!(sys.get_notifications().iter().take(20).map(|n| format!("{} ({}): {}", n.app, n.time, n.text)).collect::<Vec<_>>())),
        x => Err(format!("{x}?")),
    }
}

/// (screenshots) a line as DeskBot would write it
pub fn test_line(ui: &AppWindow, line: &str) {
    apply(ui, line);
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
                    screen(!ui.global::<Shell>().get_screen_off());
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
                    away(&ui);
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
        panel: m.get_panel_h(),
        panel_line: m.get_con_last() != 1,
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
    if !at_home(ui) || ui.global::<crate::Phone>().get_incoming() || ui.global::<MorphG>().get_pass_open() || ui.global::<MorphG>().get_con() != 0 {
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
    // the home of the Arch session (V50S): the only one it has
    m.set_active(ui.global::<Sys>().get_arch_session() || std::env::var_os("CHEIP_MORPH").is_some());
    m.set_eco(pref("morph_eco").as_deref() == Some("1"));
    m.on_set_eco({
        let w = ui.as_weak();
        move |v| {
            save("morph_eco", if v { "1" } else { "0" });
            if let Some(ui) = w.upgrade() {
                ui.global::<MorphG>().set_eco(v);
            }
        }
    });
    m.on_bot_touch(|s| bot(&s));
    // a touch on the console: exactly one line back, for the question shown
    m.on_con_do({
        let w = ui.as_weak();
        move |r, text| {
            let Some(ui) = w.upgrade() else { return };
            // a hand laid on the screen is not an answer
            if crate::ctl_wl::many_fingers() { return; }
            let m = ui.global::<MorphG>();
            let on: Vec<usize> = slint::Model::iter(&m.get_con_opts()).enumerate().filter(|(_, o)| o.on).map(|(i, _)| i).collect();
            let (r, held) = if r == "held" { ("yes", true) } else { (r.as_str(), false) };
            bot(&format!("@IN ask {}", json!({"id": m.get_con_id().as_str(), "r": r, "held": held, "text": text.as_str(), "n": on})));
        }
    });
    m.on_con_pick({
        let w = ui.as_weak();
        move |i| {
            use slint::Model;
            let Some(ui) = w.upgrade() else { return };
            let m = ui.global::<MorphG>();
            let all = m.get_con_opts();
            for k in 0..all.row_count() {
                if let Some(mut o) = all.row_data(k) {
                    let on = if k == i as usize { !o.on || !m.get_con_many() } else { o.on && m.get_con_many() };
                    if on != o.on {
                        o.on = on;
                        all.set_row_data(k, o);
                    }
                }
            }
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

