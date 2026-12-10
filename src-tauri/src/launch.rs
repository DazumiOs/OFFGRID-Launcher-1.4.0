//! Offline launch of Vanilla, Fabric, Forge and NeoForge builds.
use crate::install::{arg_values, find_java, rule_allowed};
use crate::store::{
    clean_nick, e2s, instance_dir, load_settings, minecraft_root, valid_component, Instance,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    process::{Command, Stdio},
};
use tauri::{AppHandle, Emitter, Manager};
use std::sync::atomic::{AtomicU32, Ordering};
static GAME_PID: AtomicU32 = AtomicU32::new(0);
pub fn stop_game() -> Result<(), String> {
    let pid=GAME_PID.load(Ordering::SeqCst);
    if pid==0 { return Err("Активну гру не знайдено.".into()); }
    #[cfg(target_os="windows")]
    let status=Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
    #[cfg(not(target_os="windows"))]
    let status=Command::new("kill").args(["-9", &pid.to_string()]).status();
    status.map_err(|e|e.to_string())?;
    GAME_PID.store(0,Ordering::SeqCst);
    Ok(())
}

#[derive(Clone, Serialize)]
struct GameExit {
    id: String,
    code: Option<i32>,
}

fn expand(s: &str, values: &HashMap<String, String>) -> String {
    let mut out = s.to_string();
    for (k, v) in values {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

fn s(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}

fn offline_uuid(nick: &str) -> String {
    let mut b = md5::compute(format!("OfflinePlayer:{nick}").as_bytes()).0;
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

pub fn launch(app: &AppHandle, item: &Instance) -> Result<(), String> {
    if !valid_component(&item.version) {
        return Err("Некоректна версія Minecraft".into());
    }
    let settings = load_settings(app);
    let nick = {
        let n = clean_nick(&settings.nickname);
        if n.is_empty() {
            "Player".to_string()
        } else {
            n
        }
    };
    let memory = settings.memory.clamp(1, 32);

    let root = minecraft_root(app)?;
    let vdir = root.join("versions").join(&item.version);
    let client_jar = vdir.join(format!("{}.jar", item.version));
    let meta_file = vdir.join(format!("{}.json", item.version));
    if !client_jar.is_file() || !meta_file.is_file() {
        return Err("Файли Minecraft не знайдені. Спочатку завантаж збірку.".into());
    }
    let mut meta: Value = serde_json::from_slice(&fs::read(&meta_file).map_err(e2s)?).map_err(e2s)?;

    // Merge the selected mod-loader profile into the vanilla metadata.
    if item.loader != "Vanilla" {
        if !valid_component(&item.profile) {
            return Err(format!("{} не встановлений. Завантаж збірку ще раз.", item.loader));
        }
        let pfile = root.join("versions").join(&item.profile).join(format!("{}.json", item.profile));
        let profile: Value = serde_json::from_slice(
            &fs::read(&pfile).map_err(|_| format!("Профіль {} не знайдено. Завантаж збірку ще раз.", item.loader))?,
        ).map_err(e2s)?;
        if let Some(extra) = profile["libraries"].as_array() {
            if let Some(base) = meta["libraries"].as_array_mut() { base.extend(extra.iter().cloned()); }
        }
        for field in ["mainClass", "id", "type", "minecraftArguments"] {
            if !profile[field].is_null() { meta[field] = profile[field].clone(); }
        }
        for kind in ["jvm", "game"] {
            if let Some(extra) = profile["arguments"][kind].as_array() {
                if let Some(target) = meta["arguments"][kind].as_array_mut() { target.extend(extra.iter().cloned()); }
                else { meta["arguments"][kind] = Value::Array(extra.clone()); }
            }
        }
        if !profile["logging"].is_null() { meta["logging"] = profile["logging"].clone(); }
    }

    let java_major = meta["javaVersion"]["majorVersion"].as_u64().unwrap_or(8);
    let java = find_java(&root, java_major)
        .ok_or_else(|| format!("Java {java_major} не знайдена. Завантаж збірку ще раз."))?;

    let game_dir = instance_dir(app, item)?;
    fs::create_dir_all(&game_dir).map_err(e2s)?;
    let natives = vdir.join("natives");
    let libs_dir = root.join("libraries");

    // Class path: libraries first, game jar last (same order as the official launcher).
    let mut cp: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(libs) = meta["libraries"].as_array() {
        for lib in libs {
            if !rule_allowed(lib) {
                continue;
            }
            if let Some(p) = lib["downloads"]["artifact"]["path"].as_str() {
                let full = libs_dir.join(p);
                if full.is_file() {
                    let s = full.to_string_lossy().into_owned();
                    if seen.insert(s.clone()) {
                        cp.push(s);
                    }
                }
            }
        }
    }
    cp.push(client_jar.to_string_lossy().into_owned());
    let sep = if cfg!(windows) { ";" } else { ":" };
    let classpath = cp.join(sep);

    let assets_root = root.join("assets");
    let log_cfg = meta["logging"]["client"]["file"]["id"]
        .as_str()
        .map(|id| assets_root.join("log_configs").join(id).to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut vals: HashMap<String, String> = HashMap::new();
    for (k, v) in [
        ("auth_player_name", nick.clone()),
        ("auth_uuid", offline_uuid(&nick)),
        ("auth_access_token", "0".to_string()),
        ("auth_session", "0".to_string()),
        ("user_type", "legacy".to_string()),
        ("user_properties", "{}".to_string()),
        ("clientid", String::new()),
        ("auth_xuid", String::new()),
        (
            "version_name",
            meta["id"].as_str().unwrap_or(&item.version).to_string(),
        ),
        (
            "version_type",
            meta["type"].as_str().unwrap_or("release").to_string(),
        ),
        ("game_directory", s(&game_dir)),
        ("assets_root", s(&assets_root)),
        ("game_assets", s(&assets_root.join("virtual").join("legacy"))),
        (
            "assets_index_name",
            meta["assets"].as_str().unwrap_or("legacy").to_string(),
        ),
        ("natives_directory", s(&natives)),
        ("library_directory", s(&libs_dir)),
        ("classpath", classpath.clone()),
        ("classpath_separator", sep.to_string()),
        ("launcher_name", "OffGrid".to_string()),
        ("launcher_version", "0.9.0".to_string()),
        ("path", log_cfg),
    ] {
        vals.insert(k.to_string(), v);
    }

    let mut cmd = Command::new(java);
    cmd.current_dir(&game_dir)
        .arg("-Xms512M")
        .arg(format!("-Xmx{memory}G"));
    if let Some(log_arg) = meta["logging"]["client"]["argument"].as_str() {
        cmd.arg(expand(log_arg, &vals));
    }
    if let Some(args) = meta["arguments"]["jvm"].as_array() {
        for a in args {
            for x in arg_values(a) {
                cmd.arg(expand(&x, &vals));
            }
        }
    } else {
        cmd.arg(format!("-Djava.library.path={}", natives.display()));
        cmd.arg("-cp").arg(&classpath);
    }
    cmd.arg(meta["mainClass"].as_str().ok_or("У метаданих немає mainClass")?);
    if let Some(args) = meta["arguments"]["game"].as_array() {
        for a in args {
            for x in arg_values(a) {
                cmd.arg(expand(&x, &vals));
            }
        }
    } else if let Some(old) = meta["minecraftArguments"].as_str() {
        for x in old.split_whitespace() {
            cmd.arg(expand(x, &vals));
        }
    }

    // Everything the game prints goes to launcher.log inside the build folder.
    let log = File::create(game_dir.join("launcher.log")).map_err(e2s)?;
    let log_err = log.try_clone().map_err(e2s)?;
    cmd.stdout(Stdio::from(log)).stderr(Stdio::from(log_err));

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не вдалося запустити Java: {e}"))?;
    GAME_PID.store(child.id(), Ordering::SeqCst);
    let handle = app.clone();
    let id = item.id.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|st| st.code());
        GAME_PID.store(0, Ordering::SeqCst);
        let _ = handle.emit("game-exit", GameExit { id, code });
        if load_settings(&handle).minimize_to_tray {
            if let Some(window) = handle.get_webview_window("main") {
                let hidden = window.is_visible().map(|visible| !visible).unwrap_or(true);
                if hidden {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        }
    });
    Ok(())
}
