//! Linux apps in the Store: a curated set of light GTK apps from Alpine
//! (the same repositories as the system), installed with apk by the helper
//! and opened as Wayland windows like the browser. Each one was checked
//! for armv7 on Alpine edge (02/12/2026). 0.5.9: only light apps made for
//! touch are offered; heavy ones (WebKit, GL) stay known only for removal
use std::path::{Path, PathBuf};

pub struct Curated {
    pub pkg: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub category: &'static str,
    /// desktop file id (also the Wayland app_id)
    pub desktop: &'static str,
    pub about: &'static str,
    /// still known (to open and remove it if installed) but no longer offered:
    /// its layout does not fit a phone
    pub hidden: bool,
}

pub const CURATED: &[Curated] = &[
    Curated { pkg: "amberol", name: "Amberol", summary: "A small, beautiful music player", category: "Music", desktop: "io.bassi.Amberol", about: "Plays your music files with the album colors behind them. Drag a folder in, press play. Nothing else to set up.", hidden: true },
    Curated { pkg: "foliate", name: "Foliate", summary: "Read ebooks, EPUB and more", category: "Books", desktop: "com.github.johnfactotum.Foliate", about: "Reads EPUB, Mobi, FB2 and comic books, with themes, bookmarks, notes and a dictionary.", hidden: true },
    Curated { pkg: "tuba", name: "Tuba", summary: "Mastodon and the Fediverse", category: "Social", desktop: "dev.geopjr.Tuba", about: "Follow people on Mastodon and the Fediverse: timelines, replies, notifications, made for phones.", hidden: false },
    Curated { pkg: "dialect", name: "Dialect", summary: "Translate text between languages", category: "Tools", desktop: "app.drey.Dialect", about: "Translates text with free translation services, with pronunciation and history.", hidden: false },
    Curated { pkg: "gnome-console", name: "Console", summary: "A terminal for the phone", category: "Tools", desktop: "org.gnome.Console", about: "Run commands on Cheip OS, with tabs and a touch keyboard.", hidden: false },
    Curated { pkg: "gnome-chess", name: "Chess", summary: "Play chess against the phone", category: "Games", desktop: "org.gnome.Chess", about: "Chess against the computer or a friend, at several levels.", hidden: false },
    Curated { pkg: "gnome-text-editor", name: "Text Editor", summary: "Write and edit text files", category: "Tools", desktop: "org.gnome.TextEditor", about: "A simple text editor with tabs, search, dark mode and autosave.", hidden: false },
    Curated { pkg: "loupe", name: "Image Viewer", summary: "Look at photos and pictures", category: "Photos", desktop: "org.gnome.Loupe", about: "Opens photos and pictures fast, with zoom and rotate by touch.", hidden: true },
    Curated { pkg: "gnome-weather", name: "Weather", summary: "Forecast for your places", category: "Weather", desktop: "org.gnome.Weather", about: "Current conditions and the forecast by hour and by day for the places you add.", hidden: true },
    Curated { pkg: "gnome-sudoku", name: "Sudoku", summary: "The classic number puzzle", category: "Games", desktop: "org.gnome.Sudoku", about: "Sudoku at four levels, with hints, notes and a printable mode.", hidden: true },
    // preinstalled on the LG V50S (not offered in the Store): libcamera + GStreamer
    Curated { pkg: "cheip-camera", name: "Camera", summary: "Take photos", category: "Photos", desktop: "org.cheip.Camera", about: "Main, wide and front cameras, tap to focus.", hidden: true },
    // made for phones (GNOME mobile / Phosh apps), in the Alpine repositories
    Curated { pkg: "warp", name: "Warp", summary: "Send files to a computer or phone", category: "Tools", desktop: "app.drey.Warp", about: "Sends files between devices with a short code, over the internet, encrypted end to end.", hidden: false },
    Curated { pkg: "flare", name: "Flare", summary: "Signal messages", category: "Social", desktop: "de.schmidhuberj.Flare", about: "An unofficial Signal client: link it to your phone's Signal and chat from here.", hidden: false },
    Curated { pkg: "dino", name: "Dino", summary: "Chat over XMPP", category: "Social", desktop: "im.dino.Dino", about: "Modern XMPP chat with encryption, group chats and file sharing.", hidden: false },
    Curated { pkg: "komikku", name: "Komikku", summary: "Read manga and comics", category: "Books", desktop: "info.febvre.Komikku", about: "Reads manga, webtoons and comics from many online sources or from files, made for phones.", hidden: false },
    Curated { pkg: "solanum", name: "Solanum", summary: "Focus timer", category: "Tools", desktop: "org.gnome.Solanum", about: "Work in short focused sessions with breaks in between, the Pomodoro way.", hidden: false },
    Curated { pkg: "gnome-mines", name: "Mines", summary: "Clear the field, mind the mines", category: "Games", desktop: "org.gnome.Mines", about: "The puzzle of the hidden mines, in small, medium and large fields.", hidden: true },
];

pub fn shell_id(pkg: &str) -> String {
    format!("linux.{pkg}")
}

pub fn by_id(id: &str) -> Option<&'static Curated> {
    let pkg = id.strip_prefix("linux.")?;
    CURATED.iter().find(|c| c.pkg == pkg)
}

fn desktop_path(c: &Curated) -> PathBuf {
    PathBuf::from(format!("/usr/share/applications/{}.desktop", c.desktop))
}

pub fn installed(c: &Curated) -> bool {
    desktop_path(c).exists()
}

fn desktop_field(text: &str, key: &str) -> Option<String> {
    let mut in_entry = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(v) = l.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// The command line from the desktop file, without the %f %U field codes
pub fn command(id: &str) -> Option<Vec<String>> {
    if crate::arch::enabled() {
        let id = id.strip_prefix("linux.")?;
        return arch_entries(|entries| entries.iter().find(|entry| entry.id == id)
            .map(|entry| vec!["gio".into(), "launch".into(), entry.path.to_string_lossy().into_owned()]));
    }
    let c = by_id(id)?;
    let text = std::fs::read_to_string(desktop_path(c)).ok()?;
    let exec = desktop_field(&text, "Exec")?;
    let argv: Vec<String> = exec.split_whitespace().filter(|a| !a.starts_with('%')).map(|a| a.trim_matches('"').to_string()).collect();
    (!argv.is_empty()).then_some(argv)
}

/// The app's icon from the icon theme: the biggest PNG, else the SVG
pub fn icon(c: &Curated) -> Option<PathBuf> {
    let name = std::fs::read_to_string(desktop_path(c)).ok().and_then(|t| desktop_field(&t, "Icon")).unwrap_or_else(|| c.desktop.to_string());
    find_icon(&name)
}

fn find_icon(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.exists());
    }
    for size in ["256x256", "128x128", "96x96", "64x64", "48x48"] {
        let p = PathBuf::from(format!("/usr/share/icons/hicolor/{size}/apps/{name}.png"));
        if p.exists() {
            return Some(p);
        }
    }
    let svg = PathBuf::from(format!("/usr/share/icons/hicolor/scalable/apps/{name}.svg"));
    if svg.exists() {
        return Some(svg);
    }
    let pix = PathBuf::from(format!("/usr/share/pixmaps/{name}.png"));
    pix.exists().then_some(pix)
}

/// Installed Linux apps: (package, name), for Settings > Storage
pub fn installed_pkgs() -> Vec<(String, String)> {
    CURATED.iter().filter(|c| installed(c)).map(|c| (c.pkg.to_string(), c.name.to_string())).collect()
}

/// Installed Linux apps for the home: (shell id, name, icon)
pub fn installed_apps() -> Vec<(String, String, Option<PathBuf>)> {
    if crate::arch::enabled() {
        return arch_entries(|entries| entries.iter().map(|entry|
            (shell_id(&entry.id), entry.name.clone(), entry.icon.clone())).collect());
    }
    CURATED.iter().filter(|c| installed(c)).map(|c| (shell_id(c.pkg), c.name.to_string(), icon(c))).collect()
}

/// The Wayland app_id belongs to this Linux app
pub fn matches_app_id(app_id_lower: &str) -> Option<String> {
    if crate::arch::enabled() {
        return arch_entries(|entries| entries.iter().find(|entry|
            entry.id.eq_ignore_ascii_case(app_id_lower)
                || entry.window_class.as_ref().is_some_and(|name| name.eq_ignore_ascii_case(app_id_lower))
        ).map(|entry| shell_id(&entry.id)));
    }
    CURATED
        .iter()
        .find(|c| installed(c) && (app_id_lower == c.desktop.to_lowercase() || app_id_lower.contains(&c.pkg.replace("gnome-", ""))))
        .map(|c| shell_id(c.pkg))
}

pub fn progress_file(pkg: &str) -> PathBuf {
    Path::new("/run").join(format!("cheip-linux-{pkg}.progress"))
}

#[derive(Clone)]
struct DesktopEntry {
    id: String,
    path: PathBuf,
    name: String,
    icon: Option<PathBuf>,
    window_class: Option<String>,
}

thread_local! {
    static ENTRIES: std::cell::RefCell<Option<Vec<DesktopEntry>>> = const { std::cell::RefCell::new(None) };
}

fn arch_entries<T>(f: impl FnOnce(&[DesktopEntry]) -> T) -> T {
    ENTRIES.with_borrow_mut(|cache| {
        let entries = cache.get_or_insert_with(scan_desktop_entries);
        f(entries)
    })
}

pub fn refresh_entries() {
    if crate::arch::enabled() {
        ENTRIES.with_borrow_mut(|cache| *cache = None);
    }
}

fn scan_desktop_entries() -> Vec<DesktopEntry> {
    let user = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let system = std::env::var_os("XDG_DATA_DIRS").filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for root in user.into_iter().chain(std::env::split_paths(&system)).filter(|dir| dir.is_absolute()) {
        let apps = root.join("applications");
        let mut pending = vec![apps.clone()];
        while let Some(dir) = pending.pop() {
            let Ok(children) = std::fs::read_dir(dir) else { continue };
            for child in children.flatten() {
                let path = child.path();
                if child.file_type().is_ok_and(|kind| kind.is_dir()) {
                    pending.push(path);
                    continue;
                }
                if path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
                    continue;
                }
                let Some(relative) = path.strip_prefix(&apps).ok().and_then(|rel| rel.to_str()) else { continue };
                let id = relative.trim_end_matches(".desktop").replace('/', "-");
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let field = |key| desktop_field(&text, key);
                if id.eq_ignore_ascii_case("waydroid") || id.to_ascii_lowercase().starts_with("waydroid.")
                    || field("Exec").is_some_and(|exec| exec.split_whitespace().any(|arg| arg.rsplit('/').next() == Some("waydroid")))
                    || field("Type").as_deref() != Some("Application")
                    || field("Hidden").as_deref() == Some("true")
                    || field("NoDisplay").as_deref() == Some("true")
                    || field("Exec").is_none()
                {
                    continue;
                }
                let Some(name) = field("Name") else { continue };
                let icon = field("Icon").and_then(|name| find_icon(&name));
                entries.push(DesktopEntry { id, path, name, icon, window_class: field("StartupWMClass") });
            }
        }
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    entries
}
