//! Arch package search. Installation is handed to an interactive terminal.
use crate::{AppWindow, StoreG, StoreItem};
use serde::Deserialize;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{cell::Cell, io::Read, process::Command, time::Duration};

thread_local! {
    static SEARCH: slint::Timer = slint::Timer::default();
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AurPackage {
    name: String,
    version: String,
    description: Option<String>,
    package_base: Option<String>,
}

#[derive(Deserialize)]
struct AurResponse {
    results: Vec<AurPackage>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"@._+-".contains(&byte))
}

struct Package {
    repo: String,
    name: String,
    version: String,
    description: String,
}

fn package(repo: &str, name: &str, version: &str, description: &str) -> Package {
    Package {
        repo: repo.into(),
        name: name.into(),
        version: version.into(),
        description: description.into(),
    }
}

fn store_item(p: Package) -> StoreItem {
    StoreItem {
        id: format!("{}/{}", p.repo, p.name).into(),
        name: p.name.into(),
        summary: p.description.into(),
        category: p.repo.clone().into(),
        version: p.version.into(),
        action: if p.repo == "AUR" { "Review" } else { "Install" }.into(),
        fixed: true,
        ..Default::default()
    }
}

fn official(query: &str) -> Result<Vec<Package>, ()> {
    let out = Command::new("pacman")
        .args(["-Ss", "--", query])
        .env("LC_ALL", "C")
        .output()
        .map_err(|_| ())?;
    if !out.status.success() && !(out.status.code() == Some(1) && out.stderr.is_empty()) {
        return Err(());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines().peekable();
    let mut rows = Vec::new();
    while let Some(line) = lines.next() {
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some((repo, name)) = fields.next().and_then(|id| id.split_once('/')) else {
            continue;
        };
        let Some(version) = fields.next() else {
            continue;
        };
        let desc = lines
            .next_if(|line| line.starts_with(char::is_whitespace))
            .unwrap_or("")
            .trim();
        if valid_name(repo) && valid_name(name) {
            rows.push(package(repo, name, version, desc));
        }
        if rows.len() == 60 {
            break;
        }
    }
    Ok(rows)
}

fn aur(query: &str) -> Result<Vec<Package>, ()> {
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build()
        .get("https://aur.archlinux.org/rpc/v5/search")
        .query("arg", query)
        .query("by", "name-desc")
        .call()
        .map_err(|_| ())?;
    let result: AurResponse = response.into_json().map_err(|_| ())?;
    Ok(result
        .results
        .into_iter()
        .filter(|p| valid_name(&p.name))
        .take(60)
        .map(|p| {
            package(
                "AUR",
                &p.name,
                &p.version,
                p.description.as_deref().unwrap_or(""),
            )
        })
        .collect())
}

fn search(ui: &AppWindow, query: &str) {
    let g = ui.global::<StoreG>();
    let generation = GENERATION.with(|n| {
        let next = n.get() + 1;
        n.set(next);
        next
    });
    SEARCH.with(|timer| timer.stop());
    let query = query.trim().to_owned();
    g.set_detail_open(false);
    g.set_results(ModelRc::default());
    g.set_loading(query.chars().count() >= 2);
    if !g.get_loading() {
        g.set_state("Enter at least two characters".into());
        return;
    }
    g.set_state("Searching packages…".into());
    let weak = ui.as_weak();
    SEARCH.with(|timer| {
        timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(320),
            move || {
                let weak = weak.clone();
                let query = query.clone();
                crate::bg(move || {
                    let (official, aur) = std::thread::scope(|scope| {
                        let official = scope.spawn(|| official(&query));
                        let aur = aur(&query);
                        (official.join().unwrap_or(Err(())), aur)
                    });
                    let label = match (&official, &aur) {
                        (Err(()), Err(())) => "Arch repositories and AUR are unavailable",
                        (Err(()), _) => "Arch repositories unavailable · showing AUR",
                        (_, Err(())) => "AUR unavailable · showing Arch repositories",
                        _ => "Arch repositories and AUR",
                    };
                    let rows: Vec<_> = official
                        .unwrap_or_default()
                        .into_iter()
                        .chain(aur.unwrap_or_default())
                        .collect();
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        if GENERATION.with(Cell::get) != generation {
                            return;
                        }
                        let g = ui.global::<StoreG>();
                        g.set_results(ModelRc::new(VecModel::from(
                            rows.into_iter().map(store_item).collect::<Vec<_>>(),
                        )));
                        g.set_state(
                            if g.get_results().row_count() == 0
                                && label == "Arch repositories and AUR"
                            {
                                "No matching packages".into()
                            } else {
                                label.into()
                            },
                        );
                        g.set_loading(false);
                    });
                });
            },
        )
    });
}

fn executable(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            dir.join(name)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

fn install(ui: &AppWindow, id: &str) {
    let Some((repo, name)) = id.split_once('/') else {
        return;
    };
    if !valid_name(repo) || !valid_name(name) {
        return;
    }
    let is_root = unsafe { libc::geteuid() } == 0;
    if repo == "AUR" && is_root {
        crate::controller::toast(ui, "Build AUR packages from an unprivileged account");
        return;
    }
    let Some(terminal) = ["foot", "kitty", "alacritty", "konsole", "wezterm"]
        .into_iter()
        .find(|t| executable(t))
    else {
        crate::controller::toast(
            ui,
            "Install a Wayland terminal such as foot, kitty or alacritty",
        );
        return;
    };
    let package = format!("{repo}/{name}");
    let args = if repo == "AUR" {
        let Some(helper) = ["paru", "yay"].into_iter().find(|h| executable(h)) else {
            crate::controller::toast(ui, "Install paru or yay to build AUR packages");
            return;
        };
        vec![helper, "-S", "--aur", "--", name]
    } else if is_root {
        vec!["pacman", "-S", "--", &package]
    } else {
        vec!["sudo", "pacman", "-S", "--", &package]
    };
    let prefix: &[&str] = match terminal {
        "foot" | "kitty" => &[],
        "wezterm" => &["start", "--"],
        _ => &["-e"],
    };
    let command = prefix
        .iter()
        .copied()
        .chain(args)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    crate::ctl_wl::launch_terminal(ui, terminal, &command);
}

pub fn wire(ui: &AppWindow) {
    let g = ui.global::<StoreG>();
    let w = ui.as_weak();
    g.on_refresh(move || {
        if let Some(ui) = w.upgrade() {
            search(&ui, &ui.global::<StoreG>().get_query());
        }
    });
    let w = ui.as_weak();
    g.on_search(move |query| {
        if let Some(ui) = w.upgrade() {
            ui.global::<StoreG>().set_query(query.clone());
            search(&ui, &query);
        }
    });
    let w = ui.as_weak();
    g.on_open_detail(move |id| {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<StoreG>();
        let Some(mut item) = g.get_results().iter().find(|item| item.id == id) else { return };
        g.set_detail_desc(item.summary.clone());
        let detail = if item.category == "AUR" {
            format!("AUR · {}\nReview PKGBUILD before installing.\nhttps://aur.archlinux.org/packages/{}", item.version, item.name)
        } else {
            format!("Arch repository: {} · {}", item.category, item.version)
        };
        g.set_detail_meta(detail.into());
        item.action = "Install".into();
        g.set_detail(item);
        g.set_detail_open(true);
    });
    let w = ui.as_weak();
    g.on_open_recipe(move || {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<StoreG>();
        let item = g.get_detail();
        if item.category != "AUR" || !valid_name(&item.name) {
            return;
        }
        let name = item.name.to_string();
        let weak = ui.as_weak();
        g.set_detail_desc("Loading PKGBUILD…".into());
        crate::bg(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(8))
                .build();
            let base = agent
                .get("https://aur.archlinux.org/rpc/v5/info")
                .query("arg[]", &name)
                .call()
                .ok()
                .and_then(|response| response.into_json::<AurResponse>().ok())
                .and_then(|response| {
                    response
                        .results
                        .into_iter()
                        .find(|package| package.name == name)
                })
                .and_then(|package| package.package_base)
                .filter(|base| valid_name(base))
                .unwrap_or_else(|| name.clone());
            let result = agent
                .get("https://aur.archlinux.org/cgit/aur.git/plain/PKGBUILD")
                .query("h", &base)
                .call()
                .ok()
                .and_then(|response| {
                    let mut bytes = Vec::new();
                    response
                        .into_reader()
                        .take(24 * 1024 + 1)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    if bytes.len() > 24 * 1024 {
                        return None;
                    }
                    let recipe = String::from_utf8(bytes).ok()?;
                    (!recipe.trim_start().starts_with('<') && !recipe.is_empty()).then_some(recipe)
                });
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let g = ui.global::<StoreG>();
                if g.get_detail_open() && g.get_detail().id == format!("AUR/{name}") {
                    g.set_detail_desc(
                        result
                            .unwrap_or_else(|| {
                                format!(
                        "Could not load PKGBUILD. See https://aur.archlinux.org/packages/{name}"
                    )
                            })
                            .into(),
                    );
                }
            });
        });
    });
    let w = ui.as_weak();
    g.on_act(move |id| {
        let Some(ui) = w.upgrade() else { return };
        let g = ui.global::<StoreG>();
        if !g.get_results().iter().any(|item| item.id == id) {
            return;
        }
        if id.starts_with("AUR/") && (!g.get_detail_open() || g.get_detail().id != id) {
            g.invoke_open_detail(id);
        } else {
            install(&ui, &id);
        }
    });
}
