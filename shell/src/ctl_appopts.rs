//! Options and info of each Cheip app: the gear at the top right of the app,
//! Settings > Apps and the Store lead here. Every option does something real
//! and is saved in the prefs.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::appinfo;
use crate::controller::{self, Shared, FIXED_APPS, SYSTEM_APPS};
use crate::{AppOpts, AppWindow, OptRow};

fn pref(key: &str) -> Option<String> {
    controller::shared().and_then(|st| st.borrow().store.data.prefs.get(key).cloned())
}

fn save(key: &str, v: String) {
    if let Some(st) = controller::shared() {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.store.data.prefs.insert(key.into(), v);
            s.store.save();
        }
    }
}

fn notif_on(id: &str) -> bool {
    !pref("notif_off").map(|v| v.split(',').any(|x| x == id)).unwrap_or(false)
}

fn set_notif(id: &str, on: bool) {
    let mut l: Vec<String> = pref("notif_off").unwrap_or_default().split(',').filter(|x| !x.is_empty() && *x != id).map(String::from).collect();
    if !on {
        l.push(id.into());
    }
    save("notif_off", l.join(","));
}

fn switch(key: &str, label: &str, hint: &str, on: bool) -> OptRow {
    OptRow { key: key.into(), label: label.into(), hint: hint.into(), kind: 0, on, choices: ModelRc::default(), sel: 0 }
}

fn choice(key: &str, label: &str, hint: &str, items: &[&str], sel: i32) -> OptRow {
    let c: Vec<SharedString> = items.iter().map(|s| (*s).into()).collect();
    OptRow { key: key.into(), label: label.into(), hint: hint.into(), kind: 1, on: false, choices: ModelRc::new(VecModel::from(c)), sel }
}

fn action(key: &str, label: &str, hint: &str) -> OptRow {
    OptRow { key: key.into(), label: label.into(), hint: hint.into(), kind: 2, on: false, choices: ModelRc::default(), sel: 0 }
}

fn num(key: &str, def: i32) -> i32 {
    pref(key).and_then(|v| v.parse().ok()).unwrap_or(def)
}

/// What each app lets you change
fn options(ui: &AppWindow, id: &str) -> Vec<OptRow> {
    match id {
        "phone" => vec![
            switch("vibrate_ring", "Vibrate when ringing", "Also vibrate for calls", ui.global::<crate::Sys>().get_vibrate_on_ring()),
            switch("notif", "Missed call notifications", "", notif_on("phone")),
        ],
        "messages" => vec![switch("notif", "Notifications", "New messages in the shade and on the lock screen", notif_on("messages"))],
        "browser" => vec![
            switch("lite", "Lite mode", "No ads or trackers, pages open faster", ui.global::<crate::WebG>().get_lite()),
            switch("web_gpu", "Faster scrolling (GPU)", "Pages drawn by the graphics chip. If pages look wrong, turn it off", web_gpu_file().map(|f| std::fs::read_to_string(f).map(|v| v.trim() != "0").unwrap_or(true)).unwrap_or(true)),
            switch("web_lowres", "Faster pages", "Pages drawn at half the resolution: much less work for the processor, softer text", std::fs::read_to_string(web_file("lowres").unwrap_or_default()).map(|v| v.trim() == "1").unwrap_or(false)),
            action("clear_history", "Clear history", "Forget every visited page"),
        ],
        "files" => vec![switch("files_hidden", "Show hidden files", "System files, to look at only: they can't be deleted or changed", pref("files_hidden").as_deref() == Some("1"))],
        "store" => vec![
            switch("notif", "Update notifications", "Tell me when apps can be updated", notif_on("store")),
            action("check", "Check for updates", "Android, Linux and System apps"),
        ],
        "detox" => vec![switch("detox_night", "Night clock", "While charging at night, the screen stays on with a dim clock", ui.global::<crate::DetoxG>().get_night_auto())],
        "2048" => vec![action("reset_best", "Reset best score", "")],
        "tower" => vec![action("reset_tower", "Reset best height", "")],
        "weather" => vec![choice("wx_unit", "Temperature", "", &["Celsius", "Fahrenheit"], num("wx_unit", 0))],
        "calendar" => vec![
            switch("notif", "Event reminders", "A notification before each event", notif_on("calendar")),
        ],
        "music" => vec![action("rescan", "Look for new songs", "Music, Downloads and Documents")],
        _ => vec![],
    }
}

/// Fill the page for this app and slide it in
pub fn show(ui: &AppWindow, id: &str) {
    if !crate::arch::app_enabled(id) { return; }
    let Some((_, name, _)) = SYSTEM_APPS.iter().find(|a| a.0 == id) else { return };
    let info = appinfo::local(id);
    let up = appinfo::update(id);
    let g = ui.global::<AppOpts>();
    g.set_id(id.into());
    g.set_name((*name).into());
    g.set_glyph(controller::glyph(ui, id));
    g.set_version(info.version.clone().into());
    g.set_about(info.about.clone().into());
    g.set_whatsnew(info.new.clone().into());
    let fixed = FIXED_APPS.contains(&id);
    let mut facts = format!("Part of Cheip OS {}. Updates arrive with Cheip OS updates", controller::VERSION);
    if let Some(u) = &up {
        facts = format!("Version {} is ready: {}. {}", u.version, if u.new.is_empty() { "fixes and improvements" } else { u.new.as_str() }, facts);
    }
    facts.push_str(if fixed { ". Built in: it stays on the phone" } else { ". Can be removed, and put back from the Store" });
    g.set_facts(facts.into());
    g.set_removable(!fixed);
    g.set_installed(!controller::removed(id));
    g.set_has_update(up.is_some());
    g.set_options(ModelRc::new(VecModel::from(options(ui, id))));
    g.set_open(true);
}

fn refresh(ui: &AppWindow) {
    let id = ui.global::<AppOpts>().get_id().to_string();
    ui.global::<AppOpts>().set_options(ModelRc::new(VecModel::from(options(ui, &id))));
}

pub fn wire(ui: &AppWindow, _st: &Shared) {
    let g = ui.global::<AppOpts>();
    g.on_show(|id| {
        if let Some(ui) = controller::ui_handle() {
            show(&ui, &id);
        }
    });
    g.on_toggle(|key, on| {
        let Some(ui) = controller::ui_handle() else { return };
        let id = ui.global::<AppOpts>().get_id().to_string();
        match key.as_str() {
            "notif" => set_notif(&id, on),
            "vibrate_ring" => {
                ui.global::<crate::Sys>().set_vibrate_on_ring(on);
                save("p_vibrate_ring", (on as i32).to_string());
            }
            "lite" => ui.global::<crate::WebG>().invoke_set_lite(on),
            "web_lowres" => {
                if let Some(f) = web_file("lowres") {
                    let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new("/tmp")));
                    let _ = std::fs::write(&f, if on { "1" } else { "0" });
                }
                #[cfg(feature = "native")]
                crate::ctl_wl::kill_app("browser");
                controller::toast(&ui, "Applied the next time the browser opens");
            }
            "web_gpu" => {
                if let Some(f) = web_gpu_file() {
                    // "1" on, "0" off (no file: on, the default since 0.6.26)
                    let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new("/tmp")));
                    let _ = std::fs::write(&f, if on { "1" } else { "0" });
                }
                // the engine starts again with it on the next page
                #[cfg(feature = "native")]
                crate::ctl_wl::kill_app("browser");
                controller::toast(&ui, "Applied the next time the browser opens");
            }
            "files_hidden" => {
                save("files_hidden", if on { "1".into() } else { "0".into() });
                if let Some(st) = controller::shared() {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        crate::ctl_files::refresh_folder(&ui, &mut s);
                    }
                }
            }
            "detox_night" => {
                ui.global::<crate::DetoxG>().set_night_auto(on);
                save("detox_night", if on { "1".into() } else { "0".into() });
            }
            _ => {}
        }
        refresh(&ui);
    });
    g.on_pick(|key, i| {
        let Some(ui) = controller::ui_handle() else { return };
        match key.as_str() {
            "cal_remind" => {
                save("cal_remind", i.to_string());
                ui.global::<crate::Cal>().set_default_remind(i);
            }
            "wx_unit" => {
                save("wx_unit", i.to_string());
                crate::ctl_weather::reapply(&ui);
            }
            _ => {}
        }
        refresh(&ui);
    });
    g.on_run(|key| {
        let Some(ui) = controller::ui_handle() else { return };
        match key.as_str() {
            "clear_history" => {
                #[cfg(feature = "native")]
                crate::ctl_browser::clear_history();
                controller::toast(&ui, "History cleared");
            }
            "reset_best" => {
                crate::ctl_games::reset_best(&ui);
                controller::toast(&ui, "Best score reset");
            }
            "reset_tower" => {
                crate::ctl_games::reset_tower_best(&ui);
                controller::toast(&ui, "Best height reset");
            }
            "rescan" => {
                crate::ctl_audio::scan_music(&ui);
                controller::toast(&ui, "Looking for songs");
            }
            "check" => {
                #[cfg(feature = "native")]
                crate::ctl_store::check_now(&ui);
                controller::toast(&ui, "Checking for updates");
            }
            _ => {}
        }
    });
    g.on_remove(|| {
        let Some(ui) = controller::ui_handle() else { return };
        let id = ui.global::<AppOpts>().get_id().to_string();
        if FIXED_APPS.contains(&id.as_str()) {
            return;
        }
        ui.global::<AppOpts>().set_open(false);
        let shell = ui.global::<crate::Shell>();
        if shell.get_app_open() && shell.get_app_id().as_str() == id {
            shell.invoke_close_app();
            shell.set_screen(crate::ScreenId::Home);
        }
        #[cfg(feature = "native")]
        crate::ctl_store::remove_system(&ui, &id);
    });
    g.on_add(|| {
        let Some(ui) = controller::ui_handle() else { return };
        let id = ui.global::<AppOpts>().get_id().to_string();
        #[cfg(feature = "native")]
        crate::ctl_store::add_system(&ui, &id);
        ui.global::<AppOpts>().set_installed(!controller::removed(&id));
    });
    g.on_store_page(|| {
        let Some(ui) = controller::ui_handle() else { return };
        let id = ui.global::<AppOpts>().get_id().to_string();
        ui.global::<AppOpts>().set_open(false);
        let shell = ui.global::<crate::Shell>();
        if !(shell.get_app_open() && shell.get_app_id().as_str() == "store") {
            let w = ui.window().size().to_logical(ui.window().scale_factor());
            shell.invoke_open_app("store".into(), w.width / 2.0 - 28.0, w.height / 2.0 - 28.0, 56.0);
        }
        let sg = ui.global::<crate::StoreG>();
        sg.set_tab(2);
        sg.invoke_open_detail(format!("sys:{id}").into());
    });
    g.on_update(|| {
        let Some(ui) = controller::ui_handle() else { return };
        controller::start_os_update(&ui);
        controller::toast(&ui, "Updating with Cheip OS");
        ui.global::<AppOpts>().set_has_update(false);
    });
}

/// Cheip Web's option files (gpu, lowres) in its data folder
fn web_file(name: &str) -> Option<std::path::PathBuf> {
    web_gpu_file().map(|f| f.with_file_name(name))
}

/// Cheip Web reads this file at start: GPU drawing on
fn web_gpu_file() -> Option<std::path::PathBuf> {
    let base = std::env::var("XDG_DATA_HOME").ok().map(std::path::PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| std::path::Path::new(&h).join(".local/share")))?;
    Some(base.join("cheip-web").join("gpu"))
}
