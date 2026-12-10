//! Paths, settings and the list of builds (instances).
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};
use tauri::{AppHandle, Manager};
use walkdir::WalkDir;

pub fn e2s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    /// Id of the installed Fabric profile (empty for Vanilla).
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub mods: usize,
    #[serde(default)]
    pub installed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub nickname: String,
    pub memory: u8,
    #[serde(default = "default_window_width")]
    pub window_width: u32,
    #[serde(default = "default_window_height")]
    pub window_height: u32,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub ask_before_skin_mod: bool,
    #[serde(default)]
    pub auto_install_skin_mod: bool,
}

fn default_window_width() -> u32 { 1160 }
fn default_window_height() -> u32 { 780 }
fn default_true() -> bool { true }

impl Default for Settings {
    fn default() -> Self {
        Settings {
            nickname: "Player".into(),
            memory: 4,
            window_width: 1160,
            window_height: 780,
            fullscreen: false,
            minimize_to_tray: true,
            ask_before_skin_mod: true,
            auto_install_skin_mod: false,
        }
    }
}

/// Letters, digits, '.', '-', '_' only; never a path.
pub fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
}

/// Joins `rel` to `base`, refusing anything that could escape `base`.
pub fn join_safe(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("Небезпечний шлях: {rel}"));
    }
    Ok(base.join(p))
}

pub fn clean_nick(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(16)
        .collect()
}

pub fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let p = app.path().app_local_data_dir().map_err(e2s)?;
    fs::create_dir_all(&p).map_err(e2s)?;
    Ok(p)
}

pub fn minecraft_root(app: &AppHandle) -> Result<PathBuf, String> {
    let p = data_dir(app)?.join("minecraft");
    fs::create_dir_all(&p).map_err(e2s)?;
    Ok(p)
}

pub fn instances_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let p = data_dir(app)?.join("instances");
    fs::create_dir_all(&p).map_err(e2s)?;
    Ok(p)
}

pub fn instance_dir(app: &AppHandle, item: &Instance) -> Result<PathBuf, String> {
    if !valid_component(&item.id) {
        return Err("Некоректний ідентифікатор збірки".into());
    }
    Ok(instances_dir(app)?.join(&item.id))
}

pub fn new_id() -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("og-{n}")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(e2s)?;
    fs::rename(&tmp, path).map_err(e2s)
}

pub fn load_settings(app: &AppHandle) -> Settings {
    let path = match data_dir(app) {
        Ok(d) => d.join("settings.json"),
        Err(_) => return Settings::default(),
    };
    fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .unwrap_or_default()
}

pub fn save_settings(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let path = data_dir(app)?.join("settings.json");
    write_atomic(&path, &serde_json::to_vec_pretty(s).map_err(e2s)?)
}

fn instances_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("instances.json"))
}

fn read_raw(app: &AppHandle) -> Result<Vec<Instance>, String> {
    let p = instances_file(app)?;
    if !p.exists() {
        return Ok(vec![]);
    }
    let text = fs::read_to_string(p).map_err(e2s)?;
    serde_json::from_str(&text).map_err(|e| format!("Пошкоджений instances.json: {e}"))
}

pub fn write_instances(app: &AppHandle, items: &[Instance]) -> Result<(), String> {
    let p = instances_file(app)?;
    write_atomic(&p, &serde_json::to_vec_pretty(items).map_err(e2s)?)
}

pub fn is_installed(root: &Path, item: &Instance) -> bool {
    if !valid_component(&item.version) {
        return false;
    }
    let versions = root.join("versions");
    let base_ok = versions.join(&item.version).join(".offgrid-installed").is_file();
    if item.loader != "Vanilla" {
        base_ok && valid_component(&item.profile) && versions.join(&item.profile).join(format!("{}.json", item.profile)).is_file()
    } else { base_ok }
}

/// Fills in the computed fields (mod count, installed flag).
pub fn decorate(app: &AppHandle, item: &mut Instance) -> Result<(), String> {
    let root = minecraft_root(app)?;
    let mods = instance_dir(app, item)?.join("mods");
    item.mods = if mods.is_dir() {
        WalkDir::new(&mods)
            .max_depth(1)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_type().is_file()
                    && e.path()
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("jar"))
                        .unwrap_or(false)
            })
            .count()
    } else {
        0
    };
    item.installed = is_installed(&root, item);
    Ok(())
}

pub fn list_instances(app: &AppHandle) -> Result<Vec<Instance>, String> {
    let mut items = read_raw(app)?;
    for item in items.iter_mut() {
        decorate(app, item)?;
    }
    Ok(items)
}

pub fn find_instance(app: &AppHandle, id: &str) -> Result<Instance, String> {
    let mut item = read_raw(app)?
        .into_iter()
        .find(|x| x.id == id)
        .ok_or("Збірку не знайдено")?;
    decorate(app, &mut item)?;
    Ok(item)
}

pub fn add_instance(app: &AppHandle, item: &Instance) -> Result<(), String> {
    let mut all = read_raw(app)?;
    all.push(item.clone());
    write_instances(app, &all)
}

pub fn update_instance<F: FnOnce(&mut Instance)>(
    app: &AppHandle,
    id: &str,
    f: F,
) -> Result<(), String> {
    let mut all = read_raw(app)?;
    if let Some(x) = all.iter_mut().find(|x| x.id == id) {
        f(x);
    }
    write_instances(app, &all)
}

pub fn remove_instance(app: &AppHandle, id: &str) -> Result<(), String> {
    let mut all = read_raw(app)?;
    all.retain(|x| x.id != id);
    write_instances(app, &all)
}
