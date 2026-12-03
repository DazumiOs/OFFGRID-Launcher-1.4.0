mod install;
mod launch;
mod modrinth;
mod modpack;
mod pack;
mod store;

use store::{e2s, Instance, Settings};
use tauri::AppHandle;
use tauri::{Manager, WindowEvent};
use tauri::tray::{TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState};
use tauri::menu::{Menu, MenuItem};

const FOLDERS: [&str; 6] = ["mods", "config", "resourcepacks", "shaderpacks", "saves", "root"];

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
    settings.window_width = width.clamp(780, 1800);
    settings.window_height = height.clamp(540, 1200);
    settings.fullscreen = fullscreen;
    settings.minimize_to_tray = minimize_to_tray;
    store::save_settings(&app, &settings)?;
    if let Some(window) = app.get_webview_window("main") {
        window.set_fullscreen(fullscreen).map_err(e2s)?;
        if !fullscreen {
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
    let existing_offgrid = config["loadlist"].as_array()
        .and_then(|items| items.iter().find(|entry| entry["name"] == "OffGridSkinService"))
        .cloned();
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
    if let Some(entry) = existing_offgrid { loadlist.push(entry); }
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


static SKIN_SERVICE_STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();

fn local_lan_ip() -> Result<String, String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").map_err(e2s)?;
    socket.connect("8.8.8.8:80").map_err(e2s)?;
    let ip = socket.local_addr().map_err(e2s)?.ip();
    if !ip.is_ipv4() || ip.is_loopback() {
        return Err("Не вдалося визначити IPv4-адресу локальної мережі.".into());
    }
    Ok(ip.to_string())
}

fn start_skin_http_server(data_dir: std::path::PathBuf) -> Result<(), String> {
    if SKIN_SERVICE_STARTED.get().is_some() {
        return Ok(());
    }
    let server = tiny_http::Server::http("0.0.0.0:32145")
        .map_err(|e| format!("Не вдалося запустити Skin Service на порту 32145: {e}"))?;
    SKIN_SERVICE_STARTED.set(()).map_err(|_| "Skin Service вже запущено.".to_string())?;
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let raw = request.url().split('?').next().unwrap_or("/");
            let path = raw.trim_start_matches('/');
            let mut response = None;
            if let Some(name) = path.strip_prefix("csl/").and_then(|p| p.strip_suffix(".json")) {
                let safe = store::clean_nick(name);
                if !safe.is_empty() && safe.eq_ignore_ascii_case(name) {
                    let file = data_dir.join("profiles").join(format!("{safe}.json"));
                    if let Ok(bytes) = std::fs::read(file) {
                        response = Some(tiny_http::Response::from_data(bytes)
                            .with_header(tiny_http::Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
                            .with_header(tiny_http::Header::from_bytes("Cache-Control", "public, max-age=60").unwrap()));
                    }
                }
            } else if let Some(hash) = path.strip_prefix("csl/textures/") {
                if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                    let file = data_dir.join("textures").join(format!("{hash}.png"));
                    if let Ok(bytes) = std::fs::read(file) {
                        response = Some(tiny_http::Response::from_data(bytes)
                            .with_header(tiny_http::Header::from_bytes("Content-Type", "image/png").unwrap())
                            .with_header(tiny_http::Header::from_bytes("Cache-Control", "public, max-age=86400, immutable").unwrap()));
                    }
                }
            } else if path == "health" {
                response = Some(tiny_http::Response::from_string("OffGrid Skin Service OK")
                    .with_header(tiny_http::Header::from_bytes("Content-Type", "text/plain; charset=utf-8").unwrap()));
            }
            let response = response.unwrap_or_else(|| tiny_http::Response::from_data(Vec::<u8>::new()).with_status_code(404));
            let _ = request.respond(response);
        }
    });
    Ok(())
}

#[tauri::command]
fn start_skin_service(app: AppHandle) -> Result<String, String> {
    let dir = store::data_dir(&app)?.join("offgrid-skin-service");
    std::fs::create_dir_all(dir.join("profiles")).map_err(e2s)?;
    std::fs::create_dir_all(dir.join("textures")).map_err(e2s)?;
    start_skin_http_server(dir)?;
    let ip = local_lan_ip()?;
    Ok(format!("http://{ip}:32145/csl/"))
}

#[tauri::command]
fn publish_skin_to_service(app: AppHandle, nickname: String, png_data_url: String) -> Result<String, String> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let nick = store::clean_nick(&nickname);
    if nick.is_empty() {
        return Err("Некоректний Minecraft-нікнейм.".into());
    }
    let encoded = png_data_url.strip_prefix("data:image/png;base64,")
        .ok_or("Потрібен PNG-файл.")?;
    if encoded.len() > 3_000_000 {
        return Err("PNG завеликий (максимум приблизно 2 МБ).".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).map_err(e2s)?;
    if bytes.len() < 8 || bytes[..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return Err("Файл не є коректним PNG.".into());
    }
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let dir = store::data_dir(&app)?.join("offgrid-skin-service");
    std::fs::create_dir_all(dir.join("profiles")).map_err(e2s)?;
    std::fs::create_dir_all(dir.join("textures")).map_err(e2s)?;
    std::fs::write(dir.join("textures").join(format!("{hash}.png")), &bytes).map_err(e2s)?;
    let profile = serde_json::json!({
        "username": nick,
        "textures": { "default": hash }
    });
    let tmp = dir.join("profiles").join(format!("{nick}.json.tmp"));
    let dest = dir.join("profiles").join(format!("{nick}.json"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&profile).map_err(e2s)?).map_err(e2s)?;
    std::fs::rename(&tmp, &dest).or_else(|_| {
        std::fs::copy(&tmp, &dest).map(|_| ())
    }).map_err(e2s)?;
    let _ = std::fs::remove_file(tmp);
    Ok(format!("Скін {nick} опубліковано."))
}

#[tauri::command]
fn connect_skin_service(app: AppHandle, id: String, service_root: String) -> Result<String, String> {
    let item = store::find_instance(&app, &id)?;
    let root = service_root.trim();
    if !(root.starts_with("http://") || root.starts_with("https://")) || !root.ends_with('/') || root.len() > 256 {
        return Err("Адреса сервісу має починатися з http:// або https:// та закінчуватися /".into());
    }
    if root.contains('@') || root.contains('#') || root.contains('?') {
        return Err("Некоректна адреса Skin Service.".into());
    }
    let game_dir = store::instance_dir(&app, &item)?;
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
    config["loadlist"] = serde_json::json!([
        {
            "name": "LocalSkin",
            "type": "Legacy",
            "checkPNG": false,
            "skin": "LocalSkin/skins/{USERNAME}.png",
            "model": "auto",
            "cape": "LocalSkin/capes/{USERNAME}.png",
            "elytra": "LocalSkin/elytras/{USERNAME}.png"
        },
        { "name": "OffGridSkinService", "type": "CustomSkinAPI", "root": root },
        { "name": "Mojang", "type": "MojangAPI" },
        { "name": "LittleSkin", "type": "CustomSkinAPI", "root": "https://littleskin.cn/csl/" },
        { "name": "BlessingSkin", "type": "CustomSkinAPI", "root": "https://skin.prinzeugen.net/" }
    ]);
    let tmp = config_dir.join("CustomSkinLoader.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&config).map_err(e2s)?).map_err(e2s)?;
    std::fs::rename(&tmp, &config_path).or_else(|_| {
        std::fs::copy(&tmp, &config_path).map(|_| ())
    }).map_err(e2s)?;
    let _ = std::fs::remove_file(tmp);
    Ok(format!("Збірку «{}» підключено до OffGrid Skin Service.", item.name))
}

#[tauri::command]
async fn list_game_versions() -> Result<Vec<String>, String> {
    install::list_release_versions().await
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
                let _ = window.set_size(tauri::LogicalSize::new(saved.window_width.clamp(780, 1800) as f64, saved.window_height.clamp(540, 1200) as f64));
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
            save_settings,
            save_window_preferences,
            save_skin_preferences,
            apply_local_skin,
            start_skin_service,
            publish_skin_to_service,
            connect_skin_service,
            build_share_manifest,
            import_share_manifest,
            read_instance_log,
            stop_game,
            save_game_options,
            get_game_options,
            list_game_versions,
            list_instances,
            create_instance,
            delete_instance,
            install_instance,
            launch_instance,
            open_instance_folder,
            open_launcher_folder,
            export_pack,
            import_pack,
            modrinth::search_modrinth,
            modpack::search_modpacks,
            modpack::get_modpack_details,
            modpack::list_modpack_versions,
            modpack::install_modrinth_modpack,
            modrinth::install_modrinth_project,
            modrinth::list_instance_mods,
            import_mod_files,
            modrinth::set_mod_enabled,
            modrinth::remove_instance_mod,
            modrinth::remove_modrinth_project,
            modrinth::search_modrinth_shaders,
            modrinth::install_modrinth_shader,
            modrinth::list_instance_shaders,
            modrinth::set_shader_enabled,
            modrinth::remove_instance_shader,
            modrinth::remove_modrinth_shader,
            uninstall_launcher
        ])
        .run(tauri::generate_context!())
        .expect("OffGrid Launcher failed to start");
}
