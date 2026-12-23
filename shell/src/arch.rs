use std::sync::OnceLock;

pub fn enabled() -> bool {
    static ARCH: OnceLock<bool> = OnceLock::new();
    #[cfg(target_os = "linux")]
    return *ARCH.get_or_init(|| match std::env::var("CHEIP_SESSION").as_deref() {
        Ok(session) => session == "arch",
        Err(_) => std::fs::read_to_string("/etc/os-release").is_ok_and(|text| {
            text.lines().filter_map(|line| line.strip_prefix("ID="))
                .any(|id| matches!(id.trim_matches('"'), "arch" | "archarm" | "archlinuxarm"))
        }),
    });
    #[cfg(not(target_os = "linux"))]
    *ARCH.get_or_init(|| false)
}

pub fn app_enabled(id: &str) -> bool {
    !enabled() || !matches!(id, "phone" | "messages" | "mail" | "weather")
}

pub fn widget_enabled(id: &str) -> bool {
    !enabled() || !matches!(id, "weather" | "alarm")
}

pub fn settings_page_enabled(id: &str) -> bool {
    !enabled()
        || !matches!(
            id,
            "android" | "location" | "security" | "lockscreen" | "update"
        )
}

#[cfg(feature = "native")]
mod native {
    use crate::{controller, AppWindow, Shell, Sys};
    use slint::ComponentHandle;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{self, Receiver, Sender};

    enum Audio {
        Read,
        Volume(f32),
        Step(i32),
        Mute,
    }

    fn read_audio() -> Option<(f32, bool)> {
        let out = Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output()
            .ok()?;
        let text = std::str::from_utf8(&out.stdout).ok()?;
        let value: f32 = text
            .strip_prefix("Volume: ")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        (out.status.success() && value.is_finite()).then_some((value, text.contains("[MUTED]")))
    }

    fn write_audio(args: &[&str]) -> bool {
        Command::new("wpctl")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    thread_local! {
        static AUDIO: std::cell::RefCell<Option<Sender<Audio>>> = const { std::cell::RefCell::new(None) };
    }

    fn send(command: Audio) {
        AUDIO.with_borrow(|tx| {
            if let Some(tx) = tx {
                let _ = tx.send(command);
            }
        });
    }

    pub fn volume_step(step: i32) {
        send(Audio::Step(step));
    }

    fn audio_worker(commands: Receiver<Audio>, ui: slint::Weak<AppWindow>) {
        let mut next = None;
        while let Some(mut command) = next.take().or_else(|| commands.recv().ok()) {
            if matches!(command, Audio::Volume(_)) {
                while let Ok(new) = commands.try_recv() {
                    if !matches!(new, Audio::Volume(_)) {
                        next = Some(new);
                        break;
                    }
                    command = new;
                }
            }
            let ok = match command {
                Audio::Read => true,
                Audio::Volume(value) => write_audio(&[
                    "set-volume",
                    "--limit",
                    "1.0",
                    "@DEFAULT_AUDIO_SINK@",
                    &format!("{value:.3}"),
                ]),
                Audio::Step(step) => write_audio(&[
                    "set-volume",
                    "--limit",
                    "1.0",
                    "@DEFAULT_AUDIO_SINK@",
                    if step > 0 { "5%+" } else { "5%-" },
                ]),
                Audio::Mute => write_audio(&["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            };
            // The slider already displays its own value while it is dragged.
            if matches!(command, Audio::Volume(_)) && ok {
                continue;
            }
            let state = read_audio();
            let ui = ui.clone();
            let _ = ui.upgrade_in_event_loop(move |ui| {
                let sys = ui.global::<Sys>();
                sys.set_output_available(state.is_some());
                if let Some((value, muted)) = state {
                    sys.set_output_volume(value.clamp(0.0, 1.0));
                    sys.set_output_muted(muted);
                }
                if !ok {
                    controller::toast(&ui, "Could not change the default audio output");
                }
            });
        }
    }

    pub fn wire_audio(ui: &AppWindow) {
        let (tx, rx) = mpsc::channel();
        let ready = tx.clone();
        AUDIO.with_borrow_mut(|audio| *audio = Some(tx));
        let weak = ui.as_weak();
        crate::bg(move || audio_worker(rx, weak));
        let shell = ui.global::<Shell>();
        shell.on_output_refresh(|| send(Audio::Read));
        shell.on_output_mute(|| send(Audio::Mute));
        shell.on_output_set(|value| send(Audio::Volume(value.clamp(0.0, 1.0))));
        // The interface starts before PipeWire: read once it answers
        crate::bg(move || {
            for _ in 0..120 {
                if read_audio().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let _ = ready.send(Audio::Read);
        });
    }
}

#[cfg(feature = "native")]
pub use native::{volume_step, wire_audio};
