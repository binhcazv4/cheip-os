#![cfg(all(target_os = "linux", feature = "screens"))]

use cheip_shell::{controller, store, AppWindow, Clock, ScreenId, Shell, Sys};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{self, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, PhysicalSize};
use std::{cell::Cell, rc::Rc, time::Duration};

struct TestPlatform {
    window: Rc<MinimalSoftwareWindow>,
    elapsed: Rc<Cell<Duration>>,
}

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.elapsed.get()
    }
}

fn double_click(window: &slint::Window, elapsed: &Cell<Duration>, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    for _ in 0..2 {
        window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        elapsed.set(elapsed.get() + Duration::from_millis(100));
        platform::update_timers_and_animations();
    }
}

#[test]
fn arch_home_and_both_wake_regions() {
    std::env::set_var("CHEIP_SESSION", "arch");
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let elapsed = Rc::new(Cell::new(Duration::ZERO));
    platform::set_platform(Box::new(TestPlatform {
        window: window.clone(),
        elapsed: elapsed.clone(),
    }))
    .unwrap();
    let ui = AppWindow::new().unwrap();
    ui.show().unwrap();
    window.set_size(PhysicalSize::new(900, 700));
    let fixture =
        std::env::temp_dir().join(format!("cheip-arch-session-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&fixture);
    let mut store = store::Store::open(fixture.clone());
    store
        .data
        .prefs
        .insert("widgets".into(), "weather,alarm,ram".into());
    store
        .data
        .prefs
        .insert("qs_tiles".into(), "wifi,android,alarm,dati,gps".into());
    let _state = controller::wire(&ui, store, chrono::Local::now().naive_local(), false);

    let g = ui.global::<Shell>();
    let sys = ui.global::<Sys>();
    assert_eq!(g.get_screen(), ScreenId::Home);
    assert!(!g.get_show_splash());
    assert_eq!(ui.global::<Clock>().get_tab(), 1);
    assert_eq!(g.get_widgets().iter().collect::<Vec<_>>(), ["ram"]);
    let toggles = sys
        .get_toggles()
        .iter()
        .map(|tile| tile.id)
        .collect::<Vec<_>>();
    assert!(toggles.iter().any(|id| id == "wifi"));
    for removed in ["android", "alarm", "dati", "gps"] {
        assert!(!toggles.iter().any(|id| id == removed));
    }
    for app in ["phone", "messages", "mail", "weather"] {
        assert!(!controller::catalog().iter().any(|entry| entry.0 == app));
    }

    g.invoke_open_app("settings".into(), 180.0, 160.0, 56.0);
    assert!(g.get_app_open());
    g.invoke_power_action("screen-off".into());
    assert!(g.get_screen_off());
    double_click(ui.window(), &elapsed, 400.0, 380.0);
    assert!(!g.get_screen_off());
    assert_eq!(g.get_app_id(), "settings");

    sys.invoke_pref("wake_status_only".into(), 1);
    assert!(sys.get_wake_status_only());
    g.invoke_power_action("screen-off".into());
    double_click(ui.window(), &elapsed, 400.0, 380.0);
    assert!(g.get_screen_off());
    double_click(ui.window(), &elapsed, 60.0, 12.0);
    assert!(!g.get_screen_off());
    assert_eq!(g.get_screen(), ScreenId::Home);
    assert!(g.get_app_open());
    assert_eq!(
        store::Store::open(fixture.clone()).data.prefs["p_wake_status_only"],
        "1"
    );
    let _ = std::fs::remove_dir_all(fixture);
}
