use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use gph_core::Vault;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

pub fn spawn_vault_watcher(root: &Path) -> (Option<RecommendedWatcher>, Receiver<()>) {
    let (tx, rx) = channel();
    let mut watcher = match notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            let touches_md = event.paths.iter().any(|p| {
                let s = p.to_string_lossy();
                !s.contains("/.gph/")
                    && !s.contains("\\.gph\\")
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            });
            if touches_md {
                let _ = tx.send(());
            }
        }
    }) {
        Ok(w) => w,
        Err(_) => return (None, rx),
    };
    if watcher.watch(root, RecursiveMode::Recursive).is_err() {
        return (None, rx);
    }
    (Some(watcher), rx)
}


fn last_vault_file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("gph").join("gpui-last-vault.txt"))
}

fn load_last_vault_path() -> Option<PathBuf> {
    let path = last_vault_file()?;
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        let p = PathBuf::from(trimmed);
        p.is_dir().then_some(p)
    }
}

pub fn save_last_vault_path(root: &Path) {
    if let Some(file) = last_vault_file() {
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(file, root.to_string_lossy().as_bytes());
    }
}

pub fn resolve_startup_vault() -> anyhow::Result<Vault> {
    if let Some(arg) = env::args().nth(1) {
        let p = PathBuf::from(arg);
        let vault = if p.join(".gph").is_dir() {
            Vault::open(p)?
        } else {
            Vault::init(p)?
        };
        save_last_vault_path(vault.root());
        return Ok(vault);
    }
    if let Ok(vault) = Vault::discover(".") {
        save_last_vault_path(vault.root());
        return Ok(vault);
    }
    if let Some(last) = load_last_vault_path() {
        if let Ok(vault) = Vault::open(last) {
            return Ok(vault);
        }
    }
    let fallback = PathBuf::from("graphene-vault");
    Vault::init(fallback)
}

