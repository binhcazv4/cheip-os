//! MORPH OS: the two eyes as the home. Saves its two options, carries
//! DeskBot's face lines (DeskBot runs as its own app and borrows the eyes
//! through /run/cheip-morph.sock), and turns system events into short
//! expressions. Nothing here runs while the screen is off.
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;

use slint::ComponentHandle;

use crate::controller::{self, Shared};
use crate::{AppWindow, MorphG, Shell, Sys};

const SOCK: &str = "/run/cheip-morph.sock";

/// DeskBot's expression names, in the order of the eyes' table (morph.slint)
const NAMES: [&str; 45] = [
    "neutral", "happy", "laughing", "funny", "loving", "kissy", "winking", "silly", "surprised",
    "shocked", "sad", "crying", "angry", "furious", "embarrassed", "thinking", "confused", "cool",
    "relaxed", "delicious", "confident", "sleepy", "asleep", "dizzy", "dead", "starstruck",
    "scared", "bored", "suspicious", "skeptical", "proud", "relieved", "determined", "shy",
    "mischievous", "grateful", "playful", "nervous", "annoyed", "hopeful", "lonely", "focused",
    "connecting", "listening", "charging",
];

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

/// a DeskBot emotion name to the eyes' expression
pub fn emotion(name: &str) -> i32 {
    let n = name.trim().to_lowercase();
    if let Some(i) = NAMES.iter().position(|x| *x == n) {
        return i as i32;
    }
    match n.as_str() {
        "joy" => 1,
        "love" => 4,
        "crying" => 11,
        "excited" => 25,
        "relaxed" => 18,
        _ => 0,
    }
}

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
            m.set_level(v.clamp(0.0, 1.0));
        }
        _ if s.starts_with("@EMO ") => m.set_emo(emotion(&s[5..])),
        _ if s.starts_with("@ACT ") => {
            let k = match &s[5..] {
                "shake" => 23,
                "pet" => 4,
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
                    m.set_level(0.0);
                }
            });
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn serve(_ui: slint::Weak<AppWindow>) {}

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
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/run/cheip-morph.log") {
                let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
                let _ = writeln!(f, "{ms} {t}");
            }
        }
    });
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
            react = Some(if wifi { 1 } else { 10 });
        }
        s.wifi = Some(wifi);
        let charging = sys.get_charging();
        if s.charging == Some(false) && charging {
            react = Some(25);
        }
        s.charging = Some(charging);
        let full = charging && sys.get_battery() >= 100;
        if full && !s.full {
            react = Some(2);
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

#[cfg(test)]
mod tests {
    #[test]
    fn emotions() {
        assert_eq!(super::emotion("happy"), 1);
        assert_eq!(super::emotion("Thinking"), 15);
        assert_eq!(super::emotion("charging"), 44);
        assert_eq!(super::emotion("love"), 4);
        assert_eq!(super::emotion("???"), 0);
    }
}
