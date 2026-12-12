mod install;
mod launch;
mod modrinth;
mod modpack;
mod pack;
mod store;
mod snapshots;
mod zerotier;

/// Entry point used by the Windows-only elevated ZeroTier helper mode.
pub fn run_zerotier_helper_mode(args: &[String]) -> bool {
    #[cfg(target_os = "windows")]
    { zerotier::run_zerotier_helper_mode(args) }
    #[cfg(not(target_os = "windows"))]
    { let _ = args; false }
}


use store::{e2s, Instance, Settings};
use tauri::AppHandle;
use tauri::{Manager, WindowEvent};
use tauri::tray::{TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState};
use tauri::menu::{Menu, MenuItem};

const FOLDERS: [&str; 6] = ["mods", "config", "resourcepacks", "shaderpacks", "saves", "root"];

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        || trimmed.contains('"') || trimmed.contains('\'')
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err("Дозволені лише зовнішні HTTP/HTTPS-посилання.".into());
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", trimmed])
            .spawn()
            .map_err(|e| format!("Не вдалося відкрити посилання: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(trimmed).spawn()
            .map_err(|e| format!("Не вдалося відкрити посилання: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(trimmed).spawn()
            .map_err(|e| format!("Не вдалося відкрити посилання: {e}"))?;
    }
    Ok(())
}


#[derive(serde::Serialize)]
struct JavaRuntimeInfo {
    major: u64,
    path: String,
    version: String,
    working: bool,
}

#[tauri::command]
fn get_java_runtimes(app: AppHandle) -> Result<Vec<JavaRuntimeInfo>, String> {
    let root = store::minecraft_root(&app)?;
    let mut found = Vec::new();
    for major in [8_u64, 17, 21] {
        if let Some(javaw) = install::find_java(&root, major) {
            let executable = if cfg!(windows) {
                javaw.parent()
                    .map(|p| p.join("java.exe"))
                    .filter(|p| p.is_file())
                    .unwrap_or(javaw.clone())
            } else {
                javaw.clone()
            };
            let output = std::process::Command::new(&executable).arg("-version").output();
            let (version, working) = match output {
                Ok(result) => {
                    let text = String::from_utf8_lossy(&result.stderr).trim().to_string();
                    let text = if text.is_empty() {
                        String::from_utf8_lossy(&result.stdout).trim().to_string()
                    } else { text };
                    (text.lines().next().unwrap_or("Версію не визначено").to_string(), result.status.success())
                }
                Err(error) => (format!("Не вдалося запустити: {error}"), false),
            };
            found.push(JavaRuntimeInfo {
                major,
                path: javaw.to_string_lossy().into_owned(),
                version,
                working,
            });
        }
    }
    Ok(found)
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    store::load_settings(&app)
}

#[tauri::command]
fn save_settings(app: AppHandle, nickname: String, memory: u8) -> Result<Settings, String> {
    let nick = store::clean_nick(&nickname);
    if nick.is_empty() {
        return Err("Нікнейм має містити літери, цифри або _.".into());
    }
    let s = Settings {
        nickname: nick,
        memory: memory.clamp(2, 16),
        ..store::load_settings(&app)
    };
    store::save_settings(&app, &s)?;
    Ok(s)
}

#[tauri::command]
fn save_window_preferences(
    app: AppHandle, width: u32, height: u32, fullscreen: bool, minimize_to_tray: bool
) -> Result<Settings, String> {
    let mut settings = store::load_settings(&app);
    settings.window_width = width.clamp(1160, 1800);
    settings.window_height = height.clamp(780, 1200);
    settings.fullscreen = fullscreen;
    settings.minimize_to_tray = minimize_to_tray;
    store::save_settings(&app, &settings)?;
    if let Some(window) = app.get_webview_window("main") {
        // Preserve the user's native maximized state. Applying the saved normal
        // window dimensions while maximized would unexpectedly restore a small window.
        let was_maximized = window.is_maximized().unwrap_or(false);
        window.set_fullscreen(fullscreen).map_err(e2s)?;
        if !fullscreen && !was_maximized {
            window.set_size(tauri::LogicalSize::new(settings.window_width as f64, settings.window_height as f64)).map_err(e2s)?;
        }
    }
    Ok(settings)
}

#[tauri::command]
fn save_skin_preferences(
    app: AppHandle,
    ask_before_skin_mod: bool,
    auto_install_skin_mod: bool,
) -> Result<Settings, String> {
    let mut settings = store::load_settings(&app);
    settings.ask_before_skin_mod = ask_before_skin_mod;
    settings.auto_install_skin_mod = auto_install_skin_mod;
    store::save_settings(&app, &settings)?;
    Ok(settings)
}

/// Installs the current local PNG skin into this build's CustomSkinLoader directory.
#[tauri::command]
fn apply_local_skin(app: AppHandle, id: String, nickname: String, png_data_url: String) -> Result<String, String> {
    use base64::Engine;
    let item = store::find_instance(&app, &id)?;
    let nick = store::clean_nick(&nickname);
    if nick.is_empty() {
        return Err("Спочатку вкажи коректний Minecraft-нікнейм.".into());
    }
    let encoded = png_data_url.strip_prefix("data:image/png;base64,")
        .ok_or("Скін має бути PNG у форматі data:image/png;base64.")?;
    if encoded.len() > 3_000_000 {
        return Err("PNG завеликий для встановлення (максимум приблизно 2 МБ).".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|_| "Не вдалося декодувати PNG-файл.")?;
    if bytes.len() < 8 || bytes[..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return Err("Файл не є коректним PNG.".into());
    }

    let game_dir = store::instance_dir(&app, &item)?;
    let skin_dir = game_dir.join("CustomSkinLoader").join("LocalSkin").join("skins");
    std::fs::create_dir_all(&skin_dir).map_err(e2s)?;
    let skin_path = skin_dir.join(format!("{nick}.png"));
    let tmp = skin_dir.join(format!("{nick}.png.tmp"));
    std::fs::write(&tmp, &bytes).map_err(e2s)?;
    std::fs::rename(&tmp, &skin_path).or_else(|_| {
        std::fs::copy(&tmp, &skin_path).map(|_| ())
    }).map_err(e2s)?;
    let _ = std::fs::remove_file(&tmp);

    let config_dir = game_dir.join("CustomSkinLoader");
    std::fs::create_dir_all(&config_dir).map_err(e2s)?;
    let config_path = config_dir.join("CustomSkinLoader.json");
    let mut config: serde_json::Value = if config_path.is_file() {
        std::fs::read(&config_path).ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    config["enable"] = serde_json::Value::Bool(true);
    let mut loadlist = vec![
        serde_json::json!({
            "name": "LocalSkin",
            "type": "Legacy",
            "checkPNG": false,
            "skin": "LocalSkin/skins/{USERNAME}.png",
            "model": "auto",
            "cape": "LocalSkin/capes/{USERNAME}.png",
            "elytra": "LocalSkin/elytras/{USERNAME}.png"
        })
    ];
    loadlist.extend([
        serde_json::json!({ "name": "Mojang", "type": "MojangAPI" }),
        serde_json::json!({ "name": "LittleSkin", "type": "CustomSkinAPI", "root": "https://littleskin.cn/csl/" }),
        serde_json::json!({ "name": "BlessingSkin", "type": "CustomSkinAPI", "root": "https://skin.prinzeugen.net/" })
    ]);
    config["loadlist"] = serde_json::Value::Array(loadlist);
    let config_tmp = config_dir.join("CustomSkinLoader.json.tmp");
    std::fs::write(&config_tmp, serde_json::to_vec_pretty(&config).map_err(e2s)?).map_err(e2s)?;
    std::fs::rename(&config_tmp, &config_path).or_else(|_| {
        std::fs::copy(&config_tmp, &config_path).map(|_| ())
    }).map_err(e2s)?;
    let _ = std::fs::remove_file(&config_tmp);

    Ok(format!("Локальний скін для {nick} встановлено в збірку «{}».", item.name))
}


#[tauri::command]
async fn list_game_versions() -> Result<Vec<String>, String> {
    install::list_release_versions().await
}

#[tauri::command]
async fn list_test_game_versions() -> Result<Vec<String>, String> {
    install::list_test_versions().await
}

#[tauri::command]
fn list_instances(app: AppHandle) -> Result<Vec<Instance>, String> {
    store::list_instances(&app)
}

#[tauri::command]
fn create_instance(
    app: AppHandle,
    name: String,
    version: String,
    loader: String,
) -> Result<Instance, String> {
    let name: String = name.trim().chars().take(48).collect();
    if name.is_empty() {
        return Err("Вкажи назву збірки.".into());
    }
    if !store::valid_component(&version) {
        return Err("Вибери версію Minecraft.".into());
    }
    let mut item = Instance {
        id: store::new_id(),
        name,
        version,
        loader: if ["Fabric", "Forge", "NeoForge"].contains(&loader.as_str()) { loader } else { "Vanilla".into() },
        profile: String::new(),
        mods: 0,
        installed: false,
    };
    let dir = store::instance_dir(&app, &item)?;
    for d in ["mods", "config", "resourcepacks", "shaderpacks", "saves"] {
        std::fs::create_dir_all(dir.join(d)).map_err(e2s)?;
    }
    store::add_instance(&app, &item)?;
    store::decorate(&app, &mut item)?;
    Ok(item)
}


fn copy_instance_directory(source: &std::path::Path, destination: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(destination).map_err(e2s)?;
    for entry in std::fs::read_dir(source).map_err(e2s)? {
        let entry = entry.map_err(e2s)?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let kind = entry.file_type().map_err(e2s)?;
        if kind.is_dir() {
            copy_instance_directory(&from, &to)?;
        } else if kind.is_file() {
            std::fs::copy(&from, &to).map_err(e2s)?;
        } else {
            // Skip symlinks and other special entries; instance data should be regular files.
        }
    }
    Ok(())
}

#[tauri::command]
fn rename_instance(app: AppHandle, id: String, name: String) -> Result<Instance, String> {
    let name: String = name.trim().chars().take(48).collect();
    if name.is_empty() {
        return Err("Назва збірки не може бути порожньою.".into());
    }
    store::update_instance(&app, &id, |item| item.name = name)?;
    store::find_instance(&app, &id)
}

#[tauri::command]
fn duplicate_instance(app: AppHandle, id: String, name: String) -> Result<Instance, String> {
    let source_item = store::find_instance(&app, &id)?;
    let name: String = name.trim().chars().take(48).collect();
    if name.is_empty() {
        return Err("Вкажи назву копії збірки.".into());
    }
    let mut duplicate = source_item.clone();
    duplicate.id = store::new_id();
    duplicate.name = name;
    let source_dir = store::instance_dir(&app, &source_item)?;
    let destination_dir = store::instance_dir(&app, &duplicate)?;
    if destination_dir.exists() {
        return Err("Папка для копії вже існує. Спробуй ще раз.".into());
    }
    if let Err(error) = copy_instance_directory(&source_dir, &destination_dir) {
        let _ = std::fs::remove_dir_all(&destination_dir);
        return Err(error);
    }
    if let Err(error) = store::add_instance(&app, &duplicate) {
        let _ = std::fs::remove_dir_all(&destination_dir);
        return Err(error);
    }
    store::find_instance(&app, &duplicate.id)
}

/// Removes the build with its mods and worlds, and the game files nobody else uses.
#[tauri::command]
fn delete_instance(app: AppHandle, id: String) -> Result<(), String> {
    let item = store::find_instance(&app, &id)?;
    let dir = store::instance_dir(&app, &item)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(e2s)?;
    }
    store::remove_instance(&app, &id)?;
    let remaining = store::list_instances(&app)?;
    let root = store::minecraft_root(&app)?;
    if store::valid_component(&item.version) && !remaining.iter().any(|x| x.version == item.version) {
        let _ = std::fs::remove_dir_all(root.join("versions").join(&item.version));
    }
    if store::valid_component(&item.profile) && !remaining.iter().any(|x| x.profile == item.profile) {
        let _ = std::fs::remove_dir_all(root.join("versions").join(&item.profile));
    }
    Ok(())
}

/// Downloads Minecraft (+ Fabric + Java) for the build. Safe to run again: valid files are skipped.
#[tauri::command]
async fn install_instance(app: AppHandle, id: String) -> Result<String, String> {
    let item = store::find_instance(&app, &id)?;
    install::install_game(&app, &item).await?;
    if item.loader != "Vanilla" {
        let profile = install::install_loader(&app, &item).await?;
        store::update_instance(&app, &id, |x| x.profile = profile)?;
    }
    Ok(format!("«{}» готова до запуску.", item.name))
}

#[tauri::command]
fn launch_instance(app: AppHandle, id: String) -> Result<(), String> {
    let item = store::find_instance(&app, &id)?;
    if !item.installed {
        return Err("Збірка ще не завантажена.".into());
    }
    launch::launch(&app, &item)
}

fn open_in_explorer(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let opener = "xdg-open";
    std::process::Command::new(opener)
        .arg(path)
        .spawn()
        .map_err(e2s)?;
    Ok(())
}

#[tauri::command]
fn open_instance_folder(app: AppHandle, id: String, kind: String) -> Result<(), String> {
    if !FOLDERS.contains(&kind.as_str()) {
        return Err("Невідома папка".into());
    }
    let item = store::find_instance(&app, &id)?;
    let dir = store::instance_dir(&app, &item)?;
    let path = if kind == "root" { dir } else { dir.join(&kind) };
    std::fs::create_dir_all(&path).map_err(e2s)?;
    open_in_explorer(&path)
}


fn valid_world_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 240 && !name.contains('/') && !name.contains('\\') && !name.contains(':')
        && !name.chars().any(|c| c.is_control())
        && matches!(std::path::Path::new(name).components().next(), Some(std::path::Component::Normal(_)))
        && std::path::Path::new(name).components().count() == 1
}

#[derive(serde::Serialize)]
struct WorldInfo { name: String, size_bytes: u64 }

#[tauri::command]
fn list_instance_worlds(app: AppHandle, id: String) -> Result<Vec<WorldInfo>, String> {
    let item = store::find_instance(&app, &id)?;
    let saves = store::instance_dir(&app, &item)?.join("saves");
    std::fs::create_dir_all(&saves).map_err(e2s)?;
    let mut worlds = Vec::new();
    for entry in std::fs::read_dir(&saves).map_err(e2s)? {
        let entry = entry.map_err(e2s)?;
        if !entry.file_type().map_err(e2s)?.is_dir() { continue; }
        let name = entry.file_name().to_string_lossy().to_string();
        let mut size_bytes = 0u64;
        for file in walkdir::WalkDir::new(entry.path()).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
            size_bytes = size_bytes.saturating_add(file.metadata().map(|m| m.len()).unwrap_or(0));
        }
        worlds.push(WorldInfo { name, size_bytes });
    }
    worlds.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(worlds)
}

#[tauri::command]
fn delete_instance_world(app: AppHandle, id: String, name: String) -> Result<(), String> {
    if !valid_world_name(&name) { return Err("Некоректна назва світу".into()); }
    let item = store::find_instance(&app, &id)?;
    let path = store::instance_dir(&app, &item)?.join("saves").join(&name);
    if !path.is_dir() { return Err("Світ не знайдено".into()); }
    std::fs::remove_dir_all(path).map_err(e2s)
}

#[tauri::command]
fn export_instance_world(app: AppHandle, id: String, name: String, destination: String) -> Result<String, String> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    if !valid_world_name(&name) { return Err("Некоректна назва світу".into()); }
    let item = store::find_instance(&app, &id)?;
    let source = store::instance_dir(&app, &item)?.join("saves").join(&name);
    if !source.is_dir() { return Err("Світ не знайдено".into()); }
    let file = std::fs::File::create(&destination).map_err(e2s)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for entry in walkdir::WalkDir::new(&source).into_iter().filter_map(Result::ok) {
        let path = entry.path();
        let relative = path.strip_prefix(&source).map_err(e2s)?;
        if relative.as_os_str().is_empty() { continue; }
        let name_in_zip = format!("{}/{}", name, relative.to_string_lossy().replace('\\', "/"));
        if entry.file_type().is_dir() { zip.add_directory(name_in_zip, options).map_err(e2s)?; }
        else if entry.file_type().is_file() {
            zip.start_file(name_in_zip, options).map_err(e2s)?;
            let mut input = std::fs::File::open(path).map_err(e2s)?;
            std::io::copy(&mut input, &mut zip).map_err(e2s)?;
        }
    }
    zip.finish().map_err(e2s)?;
    Ok(format!("Світ «{name}» експортовано."))
}

#[tauri::command]
fn import_instance_world(app: AppHandle, id: String, source: String) -> Result<String, String> {
    use std::io;
    let item = store::find_instance(&app, &id)?;
    let saves = store::instance_dir(&app, &item)?.join("saves");
    std::fs::create_dir_all(&saves).map_err(e2s)?;
    let file = std::fs::File::open(&source).map_err(e2s)?;
    let mut archive = zip::ZipArchive::new(file).map_err(e2s)?;
    let mut root_name: Option<String> = None;
    let mut total_size = 0u64;
    let mut has_level_dat = false;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(e2s)?;
        let Some(enclosed) = entry.enclosed_name() else { return Err("ZIP містить небезпечний шлях.".into()); };
        let parts: Vec<_> = enclosed.components().filter_map(|c| if let std::path::Component::Normal(v)=c { Some(v.to_string_lossy().to_string()) } else { None }).collect();
        if parts.is_empty() { continue; }
        let top = parts[0].clone();
        if !valid_world_name(&top) { return Err("Некоректна назва світу в архіві.".into()); }
        if root_name.as_ref().is_some_and(|r| r != &top) { return Err("ZIP має містити один світ в одній кореневій папці.".into()); }
        root_name = Some(top);
        if parts.len() == 2 && parts[1].eq_ignore_ascii_case("level.dat") { has_level_dat = true; }
        if entry.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) { return Err("ZIP містить символічне посилання, імпорт заборонено.".into()); }
        total_size = total_size.saturating_add(entry.size());
        if total_size > 8 * 1024 * 1024 * 1024 { return Err("Розмір світу в архіві перевищує ліміт 8 ГБ.".into()); }
    }
    let name = root_name.ok_or("Архів не містить папки світу")?;
    if !has_level_dat { return Err("Не знайдено level.dat. Вибери ZIP, створений експортом світу Minecraft.".into()); }
    let destination = saves.join(&name);
    if destination.exists() { return Err(format!("Світ «{name}» уже існує в цій збірці.")); }
    std::fs::create_dir_all(&destination).map_err(e2s)?;
    let extraction = (|| -> Result<(), String> {
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(e2s)?;
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else { return Err("ZIP містить небезпечний шлях.".into()); };
            let mut components = enclosed.components();
            let _root = components.next();
            let relative: std::path::PathBuf = components.filter_map(|c| if let std::path::Component::Normal(v)=c { Some(v) } else { None }).collect();
            if relative.as_os_str().is_empty() { continue; }
            if relative.components().count() != enclosed.components().count().saturating_sub(1) { return Err("ZIP містить небезпечний шлях.".into()); }
            let target = destination.join(&relative);
            if entry.is_dir() { std::fs::create_dir_all(&target).map_err(e2s)?; }
            else {
                if let Some(parent) = target.parent() { std::fs::create_dir_all(parent).map_err(e2s)?; }
                let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(e2s)?;
                io::copy(&mut entry, &mut output).map_err(e2s)?;
            }
        }
        Ok(())
    })();
    if let Err(error) = extraction { let _ = std::fs::remove_dir_all(&destination); return Err(error); }
    Ok(format!("Світ «{name}» імпортовано."))
}

#[tauri::command]
fn open_launcher_folder(app: AppHandle) -> Result<(), String> {
    open_in_explorer(&store::data_dir(&app)?)
}

#[tauri::command]
async fn export_pack(
    app: AppHandle,
    id: String,
    destination: String,
    include_saves: bool,
) -> Result<String, String> {
    let item = store::find_instance(&app, &id)?;
    pack::export(&app, &item, &destination, include_saves)
}

#[tauri::command]
async fn import_pack(app: AppHandle, source: String) -> Result<Instance, String> {
    pack::import(&app, &source)
}


#[tauri::command]
async fn build_share_manifest(app: AppHandle, id: String) -> Result<String, String> {
    pack::build_share_manifest(&app, &id).await
}

#[tauri::command]
async fn import_share_manifest(app: AppHandle, manifest: String) -> Result<String, String> {
    pack::import_share_manifest(&app, &manifest).await
}


#[derive(serde::Serialize)]
struct RepairFinding {
    severity: String,
    title: String,
    detail: String,
    evidence: String,
    recommendation: String,
    confidence: String,
    suspected_mods: Vec<ModCandidate>,
}

#[derive(serde::Serialize)]
struct InstanceDiagnostics {
    latest_log: String,
    latest_crash_name: String,
    latest_crash: String,
    crash_count: usize,
    summary: String,
    findings: Vec<RepairFinding>,
}

#[derive(serde::Serialize, Clone)]
struct ModCandidate {
    filename: String,
    mod_id: String,
    display_name: String,
    version: String,
    matched_class: String,
    confidence: String,
    reason: String,
}

fn is_platform_stack_frame(line: &str) -> bool {
    let lower = line.to_lowercase();
    let ignored = [
        "java.", "javax.", "jdk.", "sun.", "com.sun.", "net.minecraft.",
        "com.mojang.", "org.spongepowered.", "net.fabricmc.", "net.minecraftforge.",
        "cpw.mods.", "org.apache.", "org.lwjgl.", "kotlin.", "java.base/",
        "java.desktop/", "java.instrument/", "java.management/",
    ];
    ignored.iter().any(|prefix| lower.contains(prefix))
}

fn stack_frames(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("at ") || line.starts_with("\tat "))
        .filter(|line| !is_platform_stack_frame(line))
        .take(30)
        .map(|line| line.chars().take(260).collect::<String>())
        .collect()
}

fn stack_class_paths(frames: &[String]) -> Vec<(String, String)> {
    let mut classes = Vec::new();
    for frame in frames {
        let trimmed = frame.trim().trim_start_matches("at ").trim();
        let method = match trimmed.split('(').next() { Some(value) => value.trim(), None => continue };
        let mut method = method.trim_start_matches("knot//")
            .trim_start_matches("BOOTSTRAP/")
            .trim_start_matches("TRANSFORMER/")
            .trim_start_matches("LOADER/");
        if let Some((loader_prefix, transformed_name)) = method.split_once('/') {
            if loader_prefix.contains('@') { method = transformed_name; }
        }
        let class_name = match method.rsplit_once('.') { Some((name, _)) => name, None => continue };
        if class_name.is_empty() || class_name.contains(' ') { continue; }
        let path = format!("{}.class", class_name.replace('.', "/"));
        if !classes.iter().any(|(existing, _)| existing == &path) {
            classes.push((path, class_name.to_string()));
        }
    }
    classes
}

fn parse_metadata_value(text: &str, keys: &[&str]) -> String {
    for line in text.lines().take(500) {
        let trimmed = line.trim();
        for key in keys {
            if let Some((left, right)) = trimmed.split_once('=') {
                if left.trim().eq_ignore_ascii_case(key) {
                    return right.trim().trim_matches('"').trim_matches('\'').to_string();
                }
            }
            if let Some((left, right)) = trimmed.split_once(':') {
                if left.trim().trim_matches('"').eq_ignore_ascii_case(key) {
                    return right.trim().trim_matches('"').trim_matches('\'').trim_end_matches(',').to_string();
                }
            }
        }
    }
    String::new()
}

fn read_jar_metadata<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
) -> (String, String, String) {
    use std::io::Read;
    let candidates = [
        "fabric.mod.json", "quilt.mod.json", "META-INF/mods.toml",
        "META-INF/neoforge.mods.toml", "mcmod.info",
    ];
    for metadata_path in candidates {
        let mut entry = match archive.by_name(metadata_path) { Ok(entry) => entry, Err(_) => continue };
        let mut content = String::new();
        if entry.by_ref().take(256 * 1024).read_to_string(&mut content).is_err() { continue; }
        if metadata_path.ends_with(".json") {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) {
                let root = if value.is_array() { value.get(0).unwrap_or(&value) } else { &value };
                let loader = root.get("quilt_loader").unwrap_or(root);
                let metadata = root.get("metadata").unwrap_or(root);
                let id = loader.get("id").or_else(|| root.get("id")).or_else(|| root.get("modid"))
                    .and_then(|v| v.as_str()).unwrap_or("").to_string();
                let name = metadata.get("name").or_else(|| root.get("name"))
                    .and_then(|v| v.as_str()).unwrap_or("").to_string();
                let version = loader.get("version").or_else(|| root.get("version"))
                    .and_then(|v| v.as_str()).unwrap_or("").to_string();
                if !id.is_empty() || !name.is_empty() { return (id, name, version); }
            }
        } else {
            let id = parse_metadata_value(&content, &["modId", "modid"]);
            let name = parse_metadata_value(&content, &["displayName", "name"]);
            let version = parse_metadata_value(&content, &["version"]);
            if !id.is_empty() || !name.is_empty() { return (id, name, version); }
        }
    }
    (String::new(), String::new(), String::new())
}


#[derive(Clone)]
struct MixinReference {
    config: String,
    class_name: String,
    mod_id: String,
}

// Mixin failures often name the Mixin class in an error message rather than
// in a Java stack frame. Extract that explicit reference separately.
fn mixin_references(text: &str) -> Vec<MixinReference> {
    let mut found = Vec::new();

    // Fabric/Sponge commonly emits either:
    // Mixin [config.json:MixinClass from mod mod_id]
    // or: Mixin apply for mod mod_id failed config.json:MixinClass from mod mod_id -> target
    for line in text.lines() {
        let mut search_from = 0usize;
        while let Some(relative) = line[search_from..].find(".json:") {
            let json_end = search_from + relative + ".json".len();
            let config_start = line[..json_end].rfind(|ch: char| {
                ch.is_whitespace() || ch == '[' || ch == '('
            }).map(|index| index + 1).unwrap_or(0);
            let config = line[config_start..json_end].trim_matches(|ch: char| ch == '"' || ch == '\'');
            let after = &line[json_end + 1..];
            let (class_name, mod_tail) = match after.split_once(" from mod ") {
                Some(value) => value,
                None => {
                    search_from = json_end + 1;
                    if search_from >= line.len() { break; }
                    continue;
                }
            };
            let class_name = class_name.trim().trim_end_matches(']');
            let mod_id = mod_tail
                .split(|ch: char| ch.is_whitespace() || ch == ']' || ch == ',' )
                .next().unwrap_or("").trim();
            if config.ends_with(".json")
                && !class_name.is_empty()
                && !mod_id.is_empty()
                && !found.iter().any(|item: &MixinReference|
                    item.config == config && item.class_name == class_name && item.mod_id == mod_id)
            {
                found.push(MixinReference {
                    config: config.to_string(),
                    class_name: class_name.to_string(),
                    mod_id: mod_id.to_string(),
                });
            }
            search_from = json_end + 1;
            if search_from >= line.len() { break; }
        }
    }
    found
}

fn inspect_mod_archives(mods_dir: &std::path::Path, stack_classes: &[(String, String)], mixin_refs: &[MixinReference]) -> Vec<ModCandidate> {
    use std::fs::File;
    let mut results = Vec::new();
    if !mods_dir.is_dir() { return results; }
    let entries = match std::fs::read_dir(mods_dir) { Ok(entries) => entries, Err(_) => return results };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() || !path.extension().map(|ext| ext.eq_ignore_ascii_case("jar")).unwrap_or(false) { continue; }
        let filename = path.file_name().and_then(|name| name.to_str()).unwrap_or("unknown.jar").to_string();
        let file = match File::open(&path) { Ok(file) => file, Err(_) => continue };
        let mut archive = match zip::ZipArchive::new(file) { Ok(archive) => archive, Err(_) => continue };
        let (mod_id, display_name, version) = read_jar_metadata(&mut archive);
        let archive_names: std::collections::HashSet<String> =
            archive.file_names().map(|name| name.replace('\\', "/")).collect();
        let mut matched_class: Option<String> = None;
        for (class_path, class_name) in stack_classes {
            let class_is_present = archive_names.iter().any(|entry_name|
                entry_name == class_path || entry_name.ends_with(&format!("/{}", class_path))
            );
            if class_is_present {
                matched_class = Some(class_name.clone());
                break;
            }
        }

        // If the stack contains no third-party frame, use Mixin's own explicit
        // "config:MixinClass from mod <id>" failure reference. Confirm that
        // the owning JAR contains the named config and the referenced class.
        if matched_class.is_none() {
            for reference in mixin_refs.iter().filter(|reference|
                reference.mod_id == mod_id || (mod_id.is_empty() && filename.to_lowercase().contains(&reference.mod_id.to_lowercase()))
            ) {
                let config_present = archive_names.contains(&reference.config);
                if !config_present { continue; }
                let suffix = format!("/{}.class", reference.class_name);
                let direct = format!("{}.class", reference.class_name);
                if let Some(class_entry) = archive_names.iter().find(|entry_name|
                    *entry_name == &direct || entry_name.ends_with(&suffix)
                ) {
                    let class_name = class_entry.trim_end_matches(".class").replace('/', ".");
                    matched_class = Some(class_name);
                    break;
                }
            }
        }

        if let Some(class_name) = matched_class {
            results.push(ModCandidate {
                filename: filename.clone(),
                mod_id: mod_id.clone(),
                display_name: if display_name.is_empty() { filename.clone() } else { display_name.clone() },
                version: version.clone(),
                matched_class: class_name,
                confidence: "Висока для належності класу".into(),
                reason: "Клас підтверджено всередині JAR (за кадром стеку або явним посиланням Mixin). Це встановлює власника класу, але не доводить, що саме мод є першопричиною збою.".into(),
            });
        }
    }
    results
}

// Smart Repair v2: heuristic stack analysis only. It never changes game files.
fn analyze_repair_findings(log: &str, crash: &str, mod_candidates: &[ModCandidate]) -> Vec<RepairFinding> {
    let combined = format!("{}\n{}", log, crash);
    let lower = combined.to_lowercase();
    let frames = stack_frames(&combined);
    let mod_matches = mod_candidates.to_vec();
    let mut findings = Vec::new();
    let rules: [(&[&str], &str, &str, &str, &str); 10] = [
        (&["outofmemoryerror", "java heap space", "gc overhead limit exceeded"], "critical", "Недостатньо пам’яті Java", "У логах є ознака вичерпання Java heap.", "Зменшити навантаження або обережно збільшити виділену пам’ять у налаштуваннях. Не виділяй більше пам’яті, ніж реально доступно системі."),
        (&["unsupportedclassversionerror", "class file version"], "critical", "Несумісна версія Java", "Знайдено помилку формату/версії Java-класу.", "Перевір версію Java для цієї версії Minecraft і модлоадера. Не замінюй Java випадковою збіркою."),
        (&["modresolutionexception", "requires version", "depends on", "missing mandatory dependencies", "incompatible mod set"], "high", "Проблема залежностей або сумісності модів", "Лог містить повідомлення про невирішені залежності чи несумісний набір модів.", "Перевір названі в повідомленні моди, їхні версії, завантажувач і залежності. Вимикай або оновлюй моди по одному після створення контрольної точки."),
        (&["org.spongepowered.asm.mixin", "mixin apply failed", "mixinapplyerror", "critical injection failure"], "high", "Помилка Mixin", "Знайдено помилку застосування Mixin — часто вона пов’язана з несумісністю модів або версій.", "Перевір перші сторонні класи у стеку та сумісність відповідних модів із версією Minecraft і завантажувачем. Збіг назви JAR є лише кандидатом, а не доказом вини."),
        (&["nosuchmethoderror", "noclassdeffounderror", "classnotfoundexception"], "high", "Відсутній клас або метод", "Java не знайшла клас або метод, який очікує код.", "Перевір залежності та сумісність модів. Не завантажуй окремі DLL/JAR з невідомих сайтів."),
        (&["duplicate mod", "duplicate mods", "found duplicate", "already registered"], "high", "Можливий дублікат мода", "Лог повідомляє про повторний мод або ідентифікатор.", "Перевір папку mods на дублікати різних версій одного мода. Перед видаленням створи контрольну точку."),
        (&["failed to load mod", "failed to load mods", "error loading mods", "mod loading has failed"], "high", "Помилка завантаження мода", "Завантажувач повідомляє, що один або кілька модів не завантажилися.", "Переглянь першу конкретну помилку вище в журналі та перевір названий мод. Загальне повідомлення саме по собі не визначає винуватця."),
        (&["glfw error", "pixel format", "failed to create window", "could not create gl context"], "medium", "Проблема графічного середовища", "Знайдено повідомлення про створення вікна або графічний контекст.", "Онови драйвер відеокарти з офіційного джерела, вимкни графічні моди/шейдери для перевірки та повтори запуск."),
        (&["could not reserve enough space", "not enough space", "no space left on device"], "high", "Недостатньо системних ресурсів або місця", "Лог містить помилку резервування пам’яті чи вільного місця.", "Перевір вільне місце на диску та доступну оперативну пам’ять. Закрий зайві програми й повтори запуск."),
        (&["accessdeniedexception", "permission denied", "access is denied"], "medium", "Відмовлено в доступі до файлів", "Процес не зміг отримати доступ до одного з файлів або каталогів.", "Перевір права доступу до папки збірки та чи не блокує файл антивірус. Не запускай лаунчер від адміністратора без конкретної потреби."),
    ];

    for (needles, severity, title, detail, recommendation) in rules {
        if let Some(needle) = needles.iter().find(|needle| lower.contains(**needle)) {
            let needle = *needle;
            let matching_lines: Vec<&str> = combined.lines()
                .filter(|line| line.to_lowercase().contains(needle))
                .collect();
            if needle == "classnotfoundexception"
                && !matching_lines.iter().any(|line|
                    line.contains("/ERROR]") || line.contains("/FATAL]")
                )
                && !crash.to_lowercase().contains("caused by: java.lang.classnotfoundexception")
            {
                continue;
            }
            if ["glfw error", "pixel format", "failed to create window", "could not create gl context"].contains(&needle)
                && !matching_lines.iter().any(|line|
                    line.contains("/ERROR]") || line.contains("/FATAL]")
                )
            {
                continue;
            }
            let evidence = combined.lines()
                .find(|line| line.to_lowercase().contains(needle))
                .unwrap_or("Збіг знайдено в тексті журналу.")
                .trim().chars().take(240).collect::<String>();
            let is_mod_related = title.contains("Mixin")
                || title.contains("клас або метод")
                || title.contains("залежностей")
                || title.contains("завантаження мода");
            let confidence = if is_mod_related && !mod_matches.is_empty() { "Середня" } else { "Низька" };
            let suspects = if is_mod_related { mod_matches.clone() } else { Vec::new() };
            let mut detail_text = detail.to_string();
            if is_mod_related && !frames.is_empty() {
                detail_text.push_str(" Перевірено сторонні кадри Java-стеку та локальні JAR; власник знайденого класу не обов'язково є першопричиною.");
            }
            findings.push(RepairFinding {
                severity: severity.to_string(),
                title: title.to_string(),
                detail: detail_text,
                evidence,
                recommendation: recommendation.to_string(),
                confidence: confidence.to_string(),
                suspected_mods: suspects,
            });
        }
    }

    if findings.is_empty() {
        findings.push(RepairFinding {
            severity: "info".into(),
            title: "Типову причину автоматично не визначено".into(),
            detail: "У доступному фрагменті логів не знайдено відомих сигнатур. Це не означає, що проблеми немає.".into(),
            evidence: "Перевірено останній лог і найновіший crash-report, якщо він існує.".into(),
            recommendation: "Якщо гра вилетіла, надішли повний crash-report або launcher.log. Для точнішого аналізу потрібен контекст помилки, а не лише код завершення.".into(),
            confidence: "Низька".into(),
            suspected_mods: Vec::new(),
        });
    }
    findings
}


#[cfg(test)]
mod smart_repair_tests {
    use super::*;

    #[test]
    fn stack_frame_is_converted_to_exact_class_path() {
        let frames = vec!["at knot//com.cobblemon.mod.client.Model.render(Model.java:37)".to_string()];
        let classes = stack_class_paths(&frames);
        assert_eq!(classes[0].0, "com/cobblemon/mod/client/Model.class");
    }

    #[test]
    fn forge_transformer_frame_is_normalized() {
        let frames = vec!["at TRANSFORMER/examplemod@1.2.3/com.examplemod.client.Renderer.render(Renderer.java:9)".to_string()];
        let classes = stack_class_paths(&frames);
        assert_eq!(classes[0].0, "com/examplemod/client/Renderer.class");
    }

    #[test]
    fn extracts_explicit_mixin_class_and_owner_from_failure() {
        let text = "[Render thread/ERROR]: Mixin apply failed [offgrid_mixintest.mixins.json:MinecraftClientMixin from mod offgrid_mixintest]";
        let refs = mixin_references(text);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].config, "offgrid_mixintest.mixins.json");
        assert_eq!(refs[0].class_name, "MinecraftClientMixin");
        assert_eq!(refs[0].mod_id, "offgrid_mixintest");
    }

    #[test]
    fn ignores_graphics_capability_info_as_a_graphics_failure() {
        let log = "[main/INFO]: GL Caps: Using framebuffer using OpenGL 3.2";
        let findings = analyze_repair_findings(log, "", &[]);
        assert!(!findings.iter().any(|finding| finding.title == "Проблема графічного середовища"));
    }

    #[test]
    fn extracts_fabric_mixin_apply_failure_line() {
        let text = "[Render thread/ERROR]: Mixin apply for mod offgrid_mixintest failed offgrid_mixintest.mixins.json:MinecraftClientMixin from mod offgrid_mixintest -> net.minecraft.class_310: InvalidInjectionException";
        let refs = mixin_references(text);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].config, "offgrid_mixintest.mixins.json");
        assert_eq!(refs[0].class_name, "MinecraftClientMixin");
        assert_eq!(refs[0].mod_id, "offgrid_mixintest");
    }

    #[test]
    fn clean_log_does_not_invent_a_crash_cause() {
        let log = "[main/INFO]: Starting Minecraft\n[main/INFO]: Minecraft started successfully";
        let findings = analyze_repair_findings(log, "", &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, "info");
        assert!(findings[0].suspected_mods.is_empty());
    }
}

#[tauri::command]
fn get_instance_diagnostics(app: AppHandle, id: String) -> Result<InstanceDiagnostics, String> {
    let item = store::find_instance(&app, &id)?;
    let dir = store::instance_dir(&app, &item)?;

    let latest_log_path = dir.join("logs").join("latest.log");
    let latest_log = if latest_log_path.is_file() {
        let bytes = std::fs::read(&latest_log_path).map_err(e2s)?;
        let text = String::from_utf8_lossy(&bytes);
        text.chars().rev().take(30000).collect::<String>().chars().rev().collect()
    } else {
        "Файл logs/latest.log ще не створено. Запусти Minecraft хоча б один раз.".to_string()
    };

    let crash_dir = dir.join("crash-reports");
    let mut crash_files: Vec<std::path::PathBuf> = if crash_dir.is_dir() {
        std::fs::read_dir(&crash_dir)
            .map_err(e2s)?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_file() && path.extension().and_then(|x| x.to_str()) == Some("txt"))
            .collect()
    } else { Vec::new() };
    crash_files.sort_by_key(|path| {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    });
    let crash_count = crash_files.len();
    let latest_path = crash_files.last().cloned();
    let (latest_crash_name, latest_crash) = if let Some(path) = latest_path {
        let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("crash-report.txt").to_string();
        let bytes = std::fs::read(&path).map_err(e2s)?;
        let text = String::from_utf8_lossy(&bytes);
        let excerpt = text.chars().take(30000).collect::<String>();
        (name, excerpt)
    } else {
        ("".to_string(), "Звітів про аварійне завершення не знайдено.".to_string())
    };

    let mods_dir = dir.join("mods");
    let combined_for_stack = format!("{}\n{}", latest_log, latest_crash);
    let frames = stack_frames(&combined_for_stack);
    let stack_classes = stack_class_paths(&frames);
    let mixin_refs = mixin_references(&combined_for_stack);
    let mod_candidates = inspect_mod_archives(&mods_dir, &stack_classes, &mixin_refs);
    let findings = analyze_repair_findings(&latest_log, &latest_crash, &mod_candidates);
    let primary = findings.iter()
        .find(|finding| finding.severity == "critical")
        .or_else(|| findings.iter().find(|finding| finding.severity == "high"))
        .or_else(|| findings.first());
    let summary = match primary {
        Some(finding) if finding.severity != "info" => {
            if let Some(candidate) = finding.suspected_mods.first() {
                format!("Основна ознака: {}. Клас зі стеку належить модулю {} ({}). Це не доводить, що мод є першопричиною.", finding.title, candidate.display_name, candidate.filename)
            } else {
                format!("Основна виявлена ознака: {}. Це евристична оцінка, а не підтверджена причина.", finding.title)
            }
        },
        _ => "Переконливу типову причину не визначено.".to_string(),
    };
    Ok(InstanceDiagnostics { latest_log, latest_crash_name, latest_crash, crash_count, summary, findings })
}

#[tauri::command]
fn read_instance_log(app: AppHandle, id: String) -> Result<String, String> {
    let item = store::find_instance(&app, &id)?;
    let path = store::instance_dir(&app, &item)?.join("launcher.log");
    if !path.exists() { return Ok("Логів ще немає.".into()); }
    let text = std::fs::read_to_string(path).map_err(e2s)?;
    Ok(text.chars().rev().take(12000).collect::<String>().chars().rev().collect())
}

/// Copies selected local .jar files into the selected instance's mods folder.
#[tauri::command]
fn import_mod_files(app: AppHandle, id: String, sources: Vec<String>) -> Result<usize, String> {
    if sources.is_empty() { return Err("Файли для перенесення не вибрані.".into()); }
    if sources.len() > 200 { return Err("За один раз можна перенести не більше 200 файлів.".into()); }
    let item = store::find_instance(&app, &id)?;
    if !["Fabric", "Forge", "NeoForge"].contains(&item.loader.as_str()) {
        return Err("Моди можна додавати лише до збірок Fabric, Forge або NeoForge.".into());
    }
    let mods_dir = store::instance_dir(&app, &item)?.join("mods");
    std::fs::create_dir_all(&mods_dir).map_err(store::e2s)?;
    let mut copied = 0usize;
    let mut skipped = Vec::new();
    for source in sources {
        let src = std::path::PathBuf::from(&source);
        if !src.is_file() || !src.extension().map(|x| x.eq_ignore_ascii_case("jar")).unwrap_or(false) {
            skipped.push(src.file_name().unwrap_or_default().to_string_lossy().to_string());
            continue;
        }
        let name = match src.file_name().and_then(|x| x.to_str()) {
            Some(n) if !n.is_empty() && !n.contains('/') && !n.contains('\\') => n.to_string(),
            _ => { skipped.push("невідомий файл".into()); continue; }
        };
        let mut destination = mods_dir.join(&name);
        if destination.exists() {
            let stem = src.file_stem().and_then(|x| x.to_str()).unwrap_or("mod");
            let ext = src.extension().and_then(|x| x.to_str()).unwrap_or("jar");
            let mut index = 1u32;
            loop {
                destination = mods_dir.join(format!("{stem} ({index}).{ext}"));
                if !destination.exists() { break; }
                index += 1;
            }
        }
        std::fs::copy(&src, &destination).map_err(store::e2s)?;
        copied += 1;
    }
    if copied == 0 {
        return Err(if skipped.is_empty() { "Не знайдено файлів .jar для перенесення.".into() }
            else { format!("Не вдалося перенести файли. Підтримуються лише .jar. Пропущено: {}", skipped.join(", ")) });
    }
    Ok(copied)
}


#[tauri::command]
fn stop_game() -> Result<(), String> { launch::stop_game() }

#[derive(serde::Serialize)]
struct GameOptions { fov: f32, sensitivity: f32, language: String }

#[tauri::command]
fn get_game_options(app: AppHandle, id: String) -> Result<GameOptions, String> {
    let item=store::find_instance(&app,&id)?;
    let path=store::instance_dir(&app,&item)?.join("options.txt");
    let text=std::fs::read_to_string(path).unwrap_or_default();
    let mut fov=0.5f32; let mut sensitivity=0.5f32; let mut language="en_us".to_string();
    for line in text.lines() {
        if let Some(v)=line.strip_prefix("fov:") { if let Ok(n)=v.parse::<f32>() { fov=30.0+n.clamp(0.0,1.0)*80.0; } }
        if let Some(v)=line.strip_prefix("sensitivity:") { if let Ok(n)=v.parse::<f32>() { sensitivity=n.clamp(0.0,1.0); } }
        if let Some(v)=line.strip_prefix("lang:") { language=v.trim().to_string(); }
    }
    Ok(GameOptions { fov, sensitivity, language })
}

#[tauri::command]
fn save_game_options(app: AppHandle, id: String, fov: f32, sensitivity: f32, language: String) -> Result<(), String> {
    let item=store::find_instance(&app,&id)?;
    let path=store::instance_dir(&app,&item)?.join("options.txt");
    let mut lines=if path.exists(){std::fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).collect::<Vec<_>>()}else{Vec::new()};
    let values=[("fov",format!("{:.3}",(fov.clamp(30.0,110.0)-30.0)/80.0)),("sensitivity",format!("{:.2}",sensitivity.clamp(0.0,1.0))),("lang",language)];
    for (key,value) in values {
        let prefix=format!("{key}:");
        if let Some(line)=lines.iter_mut().find(|l|l.starts_with(&prefix)){*line=format!("{key}:{value}");}
        else {lines.push(format!("{key}:{value}"));}
    }
    std::fs::write(path,lines.join("\n")).map_err(e2s)
}

#[tauri::command]
fn uninstall_launcher(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(e2s)?;
        let dir = exe.parent().ok_or("Не вдалося визначити папку лаунчера")?;
        let candidates = [dir.join("uninstall.exe"), dir.join("uninstaller.exe")];
        let uninstaller = candidates.iter().find(|p| p.is_file()).ok_or(
            "Не знайдено файл деінсталятора. Видали OffGrid через Параметри Windows → Програми → Інстальовані програми."
        )?;
        std::process::Command::new(uninstaller).spawn().map_err(e2s)?;
        app.exit(0);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    { let _ = app; Err("Видалення доступне для Windows-інсталяції.".into()) }
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let saved = store::load_settings(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_size(tauri::LogicalSize::new(saved.window_width.clamp(1160, 1800) as f64, saved.window_height.clamp(780, 1200) as f64));
                let _ = window.set_fullscreen(saved.fullscreen);
            }
            let icon = app.default_window_icon().cloned().expect("Default tray icon is configured");
            let show = MenuItem::with_id(app, "show", "Відкрити OffGrid", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Вихід", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::new()
                .icon(icon)
                .menu(&menu)
                // Let a normal left click reach on_tray_icon_event and restore the window.
                .show_menu_on_left_click(false)
                .tooltip("OffGrid Launcher")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => { if let Some(window) = app.get_webview_window("main") { let _ = window.show(); let _ = window.set_focus(); } },
                    "quit" => app.exit(0),
                    _ => (),
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") { let _ = window.show(); let _ = window.set_focus(); }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            open_external_url,
            get_java_runtimes,
            save_settings,
            save_window_preferences,
            save_skin_preferences,
            apply_local_skin,
            build_share_manifest,
            import_share_manifest,
            read_instance_log,
            get_instance_diagnostics,
            stop_game,
            save_game_options,
            get_game_options,
            list_game_versions,
            snapshots::list_snapshots,
            snapshots::create_snapshot,
            snapshots::restore_snapshot,
            snapshots::delete_snapshot,
            zerotier::get_zerotier_status,
            zerotier::refresh_zerotier_status_admin,
            zerotier::join_zerotier_network,
            zerotier::leave_zerotier_network,
            zerotier::start_zerotier_service,
            zerotier::open_zerotier_app,
            zerotier::open_zerotier_services,
            zerotier::set_zerotier_autostart,
            zerotier::test_zerotier_peer,
            list_test_game_versions,
            list_instances,
            create_instance,
            delete_instance,
            rename_instance,
            duplicate_instance,
            install_instance,
            launch_instance,
            open_instance_folder,
            list_instance_worlds,
            delete_instance_world,
            export_instance_world,
            import_instance_world,
            open_launcher_folder,
            export_pack,
            import_pack,
            modrinth::search_modrinth,
            modpack::search_modpacks,
            modpack::get_modpack_details,
            modpack::list_modpack_versions,
            modpack::install_modrinth_modpack,
            modrinth::install_modrinth_project,
            modrinth::check_mod_updates,
            modrinth::check_mod_dependencies,
            modrinth::update_modrinth_project,
            modrinth::list_instance_mods,
            import_mod_files,
            modrinth::set_mod_enabled,
            modrinth::remove_instance_mod,
            modrinth::remove_modrinth_project,
            modrinth::get_modrinth_asset_details,
            modrinth::list_modrinth_asset_versions,
            modrinth::install_modrinth_asset_version,
            modrinth::search_modrinth_shaders,
            modrinth::install_modrinth_shader,
            modrinth::list_instance_shaders,
            modrinth::set_shader_enabled,
            modrinth::remove_instance_shader,
            modrinth::remove_modrinth_shader,
            modrinth::search_modrinth_resourcepacks,
            modrinth::install_modrinth_resourcepack,
            modrinth::list_instance_resourcepacks,
            modrinth::set_resourcepack_enabled,
            modrinth::remove_instance_resourcepack,
            modrinth::remove_modrinth_resourcepack,
            uninstall_launcher
        ])
        .run(tauri::generate_context!())
        .expect("OffGrid Launcher failed to start");
}
