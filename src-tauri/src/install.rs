//! Downloading Minecraft, Fabric, Forge, NeoForge and Java runtimes.
use crate::store::{e2s, join_safe, minecraft_root, valid_component, Instance};
use futures::{stream, StreamExt};
use serde::Serialize;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;
use zip::ZipArchive;

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const CONCURRENCY: usize = 16;

#[derive(Clone, Serialize)]
struct Progress {
    stage: String,
    done: usize,
    total: usize,
}

fn emit(app: &AppHandle, stage: &str, done: usize, total: usize) {
    let _ = app.emit(
        "install-progress",
        Progress {
            stage: stage.to_string(),
            done,
            total,
        },
    );
}

pub fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("OffGridLauncher/0.9.0")
        .build()
        .map_err(e2s)
}

async fn fetch_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for _attempt in 0..3 {
        match client.get(url).send().await {
            Ok(resp) => {
                if resp.status().is_success() {
                    match resp.bytes().await {
                        Ok(b) => return Ok(b.to_vec()),
                        Err(e) => last = format!("Помилка читання відповіді: {e}"),
                    }
                } else {
                    last = format!("Сервер повернув {} для {url}", resp.status());
                }
            }
            Err(e) => last = format!("Помилка завантаження: {e}"),
        }
    }
    Err(last)
}

fn write_verified(path: &Path, data: &[u8], sha1: Option<&str>) -> Result<(), String> {
    if let Some(expected) = sha1 {
        let got = format!("{:x}", Sha1::digest(data));
        if !expected.is_empty() && !got.eq_ignore_ascii_case(expected) {
            return Err(format!("Перевірка SHA-1 не пройдена: {}", path.display()));
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(e2s)?;
    }
    let tmp = path.with_extension("offgrid-tmp");
    fs::write(&tmp, data).map_err(e2s)?;
    if fs::rename(&tmp, path).is_err() {
        fs::copy(&tmp, path).map_err(e2s)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn file_sha1(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut digest = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Some(format!("{:x}", digest.finalize()))
}

fn needs_download(path: &Path, expected: Option<&str>) -> bool {
    if !path.is_file() {
        return true;
    }
    match expected.filter(|h| !h.is_empty()) {
        None => false,
        Some(h) => file_sha1(path)
            .map(|got| !got.eq_ignore_ascii_case(h))
            .unwrap_or(true),
    }
}

struct Task {
    url: String,
    path: PathBuf,
    sha1: Option<String>,
}

/// Downloads all tasks with limited concurrency, skipping files that are already valid.
async fn run_tasks(
    app: &AppHandle,
    client: &reqwest::Client,
    stage: &str,
    tasks: Vec<Task>,
) -> Result<(), String> {
    let total = tasks.len();
    if total == 0 {
        return Ok(());
    }
    emit(app, stage, 0, total);
    let done = Arc::new(AtomicUsize::new(0));
    let mut results = Box::pin(
        stream::iter(tasks)
            .map(|task| {
                let client = client.clone();
                let done = done.clone();
                let app = app.clone();
                let stage = stage.to_string();
                async move {
                    if needs_download(&task.path, task.sha1.as_deref()) {
                        let bytes = fetch_bytes(&client, &task.url).await?;
                        write_verified(&task.path, &bytes, task.sha1.as_deref())?;
                    }
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if n % 25 == 0 || n == total {
                        emit(&app, &stage, n, total);
                    }
                    Ok::<(), String>(())
                }
            })
            .buffer_unordered(CONCURRENCY),
    );
    while let Some(r) = results.next().await {
        r?;
    }
    Ok(())
}

// ---------- Mojang rules ----------

fn rule_applies(rule: &Value) -> bool {
    // Optional launcher features (demo mode, custom resolution, quick play) are never enabled.
    if rule.get("features").is_some() {
        return false;
    }
    if let Some(os) = rule.get("os") {
        if let Some(name) = os.get("name").and_then(|x| x.as_str()) {
            if name != "windows" {
                return false;
            }
        }
        // We run on 64-bit x86; Mojang only lists "x86" / "arm64" explicitly.
        if os.get("arch").is_some() {
            return false;
        }
    }
    true
}

pub fn rule_allowed(v: &Value) -> bool {
    let rules = match v.get("rules").and_then(|x| x.as_array()) {
        Some(r) => r,
        None => return true,
    };
    let mut allowed = false;
    for rule in rules {
        if !rule_applies(rule) {
            continue;
        }
        match rule.get("action").and_then(|x| x.as_str()) {
            Some("allow") => allowed = true,
            Some("disallow") => allowed = false,
            _ => {}
        }
    }
    allowed
}

pub fn arg_values(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(arg_values).collect(),
        Value::Object(o) => {
            if !rule_allowed(v) {
                return vec![];
            }
            o.get("value").map(arg_values).unwrap_or_default()
        }
        _ => vec![],
    }
}

// ---------- Java ----------

pub fn find_java(root: &Path, major: u64) -> Option<PathBuf> {
    let runtime = root.join("runtimes").join(format!("java-{major}"));
    let wanted = if cfg!(windows) { "javaw.exe" } else { "java" };
    WalkDir::new(&runtime)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| {
            e.file_type().is_file()
                && e.file_name().to_string_lossy().eq_ignore_ascii_case(wanted)
        })
        .map(|e| e.path().to_path_buf())
}

async fn ensure_java(
    app: &AppHandle,
    client: &reqwest::Client,
    root: &Path,
    major: u64,
) -> Result<(), String> {
    if find_java(root, major).is_some() {
        return Ok(());
    }
    emit(app, &format!("Java {major}"), 0, 0);
    let os = if cfg!(windows) { "windows" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x64" };
    let mut bytes = None;
    let mut last = String::new();
    for package in ["jre", "jdk"] {
        let url = format!(
            "https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/{package}/hotspot/normal/eclipse"
        );
        match fetch_bytes(client, &url).await {
            Ok(b) => {
                bytes = Some(b);
                break;
            }
            Err(e) => last = e,
        }
    }
    let bytes = bytes.ok_or_else(|| format!("Не вдалося завантажити Java {major}: {last}"))?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("Архів Java пошкоджений: {e}"))?;

    // Extract next to the final folder first, so an interrupted download never leaves a half-installed Java.
    let runtime = root.join("runtimes").join(format!("java-{major}"));
    let part = root.join("runtimes").join(format!("java-{major}.part"));
    let _ = fs::remove_dir_all(&part);
    fs::create_dir_all(&part).map_err(e2s)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(e2s)?;
        let name = entry.name().to_string();
        let rel = Path::new(&name);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            continue;
        }
        let out = part.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(e2s)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(e2s)?;
            }
            let mut file = File::create(&out).map_err(e2s)?;
            std::io::copy(&mut entry, &mut file).map_err(e2s)?;
        }
    }
    let _ = fs::remove_dir_all(&runtime);
    fs::rename(&part, &runtime).map_err(e2s)?;
    if find_java(root, major).is_none() {
        return Err(format!("Java {major} завантажено, але виконуваний файл не знайдено"));
    }
    Ok(())
}

// ---------- Vanilla ----------

fn extract_natives(jar: &Path, out_dir: &Path) -> Result<(), String> {
    let f = File::open(jar).map_err(e2s)?;
    let mut z = ZipArchive::new(f).map_err(e2s)?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(e2s)?;
        let name = e.name().to_string();
        if name.ends_with(".dll") && !name.contains('/') && !name.contains('\\') && !name.contains("..")
        {
            let mut out = File::create(out_dir.join(&name)).map_err(e2s)?;
            std::io::copy(&mut e, &mut out).map_err(e2s)?;
        }
    }
    Ok(())
}

pub async fn list_release_versions() -> Result<Vec<String>, String> {
    let client = http()?;
    let manifest: Value = client
        .get(MANIFEST_URL)
        .send()
        .await
        .map_err(|e| format!("Не вдалося отримати список версій: {e}"))?
        .error_for_status()
        .map_err(e2s)?
        .json()
        .await
        .map_err(e2s)?;
    let mut ids: Vec<String> = manifest["versions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|v| v["type"] == "release")
                .filter_map(|v| v["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    // Older versions need legacy asset handling that this launcher does not implement.
    if let Some(pos) = ids.iter().position(|v| v.as_str() == "1.12.2") {
        ids.truncate(pos + 1);
    }
    Ok(ids)
}

pub async fn list_test_versions() -> Result<Vec<String>, String> {
    let client = http()?;
    let manifest: Value = client.get(MANIFEST_URL).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    Ok(manifest["versions"].as_array().map(|items| items.iter().filter(|v| matches!(v["type"].as_str(), Some("snapshot" | "old_beta" | "old_alpha" | "release_candidate" | "pre_release"))).filter_map(|v| v["id"].as_str().map(str::to_string)).take(100).collect()).unwrap_or_default())
}

pub async fn install_game(app: &AppHandle, item: &Instance) -> Result<(), String> {
    if !valid_component(&item.version) {
        return Err("Некоректна версія Minecraft".into());
    }
    let client = http()?;
    emit(app, "Метадані", 0, 0);
    let manifest: Value = client
        .get(MANIFEST_URL)
        .send()
        .await
        .map_err(|e| format!("Не вдалося отримати список версій: {e}"))?
        .error_for_status()
        .map_err(e2s)?
        .json()
        .await
        .map_err(e2s)?;
    let entry = manifest["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["id"] == item.version.as_str()))
        .ok_or("Версію Minecraft не знайдено в офіційному маніфесті")?;
    let meta_url = entry["url"]
        .as_str()
        .ok_or("Немає посилання на метадані версії")?
        .to_string();
    let meta_bytes = fetch_bytes(&client, &meta_url).await?;
    let meta: Value = serde_json::from_slice(&meta_bytes).map_err(e2s)?;

    let root = minecraft_root(app)?;
    let version_dir = root.join("versions").join(&item.version);
    fs::create_dir_all(&version_dir).map_err(e2s)?;
    // An unfinished install must never look installed.
    let marker = version_dir.join(".offgrid-installed");
    let _ = fs::remove_file(&marker);
    write_verified(&version_dir.join(format!("{}.json", item.version)), &meta_bytes, None)?;

    let libs_dir = root.join("libraries");
    let natives_dir = version_dir.join("natives");
    fs::create_dir_all(&natives_dir).map_err(e2s)?;

    // Group 1: client jar, libraries, native libraries, logging config.
    let mut tasks: Vec<Task> = Vec::new();
    let client_info = &meta["downloads"]["client"];
    tasks.push(Task {
        url: client_info["url"]
            .as_str()
            .ok_or("У цієї версії немає клієнтського JAR")?
            .to_string(),
        path: version_dir.join(format!("{}.jar", item.version)),
        sha1: client_info["sha1"].as_str().map(String::from),
    });
    let libs: Vec<Value> = meta["libraries"].as_array().cloned().unwrap_or_default();
    for lib in &libs {
        if !rule_allowed(lib) {
            continue;
        }
        let d = &lib["downloads"];
        if let (Some(p), Some(u)) = (d["artifact"]["path"].as_str(), d["artifact"]["url"].as_str()) {
            tasks.push(Task {
                url: u.to_string(),
                path: join_safe(&libs_dir, p)?,
                sha1: d["artifact"]["sha1"].as_str().map(String::from),
            });
        }
        if let Some(key) = lib["natives"]["windows"].as_str() {
            let classifier = key.replace("${arch}", "64");
            let n = &d["classifiers"][classifier.as_str()];
            if let (Some(p), Some(u)) = (n["path"].as_str(), n["url"].as_str()) {
                tasks.push(Task {
                    url: u.to_string(),
                    path: join_safe(&libs_dir, p)?,
                    sha1: n["sha1"].as_str().map(String::from),
                });
            }
        }
    }
    let log_file = &meta["logging"]["client"]["file"];
    if let (Some(u), Some(id)) = (log_file["url"].as_str(), log_file["id"].as_str()) {
        if valid_component(id) {
            tasks.push(Task {
                url: u.to_string(),
                path: root.join("assets").join("log_configs").join(id),
                sha1: log_file["sha1"].as_str().map(String::from),
            });
        }
    }
    run_tasks(app, &client, "Файли гри", tasks).await?;

    // Old versions ship natives as separate jars that must be unpacked.
    for lib in &libs {
        if !rule_allowed(lib) {
            continue;
        }
        if let Some(key) = lib["natives"]["windows"].as_str() {
            let classifier = key.replace("${arch}", "64");
            if let Some(p) = lib["downloads"]["classifiers"][classifier.as_str()]["path"].as_str() {
                extract_natives(&join_safe(&libs_dir, p)?, &natives_dir)?;
            }
        }
    }

    // Group 2: assets (sounds, languages, ...).
    let ai = &meta["assetIndex"];
    let index_id = ai["id"].as_str().ok_or("Відсутній asset index")?;
    let index_url = ai["url"].as_str().ok_or("Відсутнє посилання asset index")?;
    if !valid_component(index_id) {
        return Err("Некоректний ідентифікатор asset index".into());
    }
    let index_path = root
        .join("assets")
        .join("indexes")
        .join(format!("{index_id}.json"));
    let index_bytes = fetch_bytes(&client, index_url).await?;
    write_verified(&index_path, &index_bytes, ai["sha1"].as_str())?;
    let index: Value = serde_json::from_slice(&index_bytes).map_err(e2s)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut asset_tasks: Vec<Task> = Vec::new();
    if let Some(objects) = index["objects"].as_object() {
        for (_name, obj) in objects {
            let hash = obj["hash"].as_str().ok_or("Некоректний asset hash")?;
            if hash.len() < 2 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            if !seen.insert(hash.to_string()) {
                continue;
            }
            asset_tasks.push(Task {
                url: format!("https://resources.download.minecraft.net/{}/{}", &hash[..2], hash),
                path: root.join("assets").join("objects").join(&hash[..2]).join(hash),
                sha1: Some(hash.to_string()),
            });
        }
    }
    run_tasks(app, &client, "Ресурси", asset_tasks).await?;

    let java_major = meta["javaVersion"]["majorVersion"].as_u64().unwrap_or(8);
    ensure_java(app, &client, &root, java_major).await?;

    fs::write(&marker, "1").map_err(e2s)?;
    Ok(())
}

// ---------- Forge / NeoForge ----------

fn exact_profile(root: &Path, id: &str) -> Result<String, String> {
    let file = root.join("versions").join(id).join(format!("{id}.json"));
    if file.is_file() { Ok(id.to_string()) } else { Err(format!("Інсталятор створився, але профіль {id} не знайдено.")) }
}

async fn run_client_installer(root: &Path, java: &Path, installer: &Path, label: &str) -> Result<(), String> {
    let status = Command::new(java)
        .arg("-jar").arg(installer).arg("--installClient").arg(root)
        .current_dir(root).status().map_err(|e| format!("Не вдалося запустити інсталятор {label}: {e}"))?;
    if !status.success() { return Err(format!("Інсталятор {label} завершився з кодом {:?}.", status.code())); }
    Ok(())
}

async fn install_forge(app: &AppHandle, item: &Instance) -> Result<String, String> {
    let client = http()?;
    emit(app, "Forge", 0, 0);
    let promotions: Value = client.get("https://maven.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json")
        .send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let promos = promotions["promos"].as_object().ok_or("Forge повернув некоректний список версій")?;
    let key = format!("{}-recommended", item.version);
    let version = promos.get(&key).and_then(Value::as_str)
        .or_else(|| promos.get(&format!("{}-latest", item.version)).and_then(Value::as_str))
        .ok_or_else(|| format!("Forge не має рекомендованої збірки для Minecraft {}.", item.version))?;
    let artifact = format!("{}-{version}", item.version);
    let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{artifact}/forge-{artifact}-installer.jar");
    let root = minecraft_root(app)?;
    let installer = root.join("installers").join(format!("forge-{artifact}-installer.jar"));
    let bytes = fetch_bytes(&client, &url).await?;
    write_verified(&installer, &bytes, None)?;
    let meta: Value = serde_json::from_slice(&fs::read(root.join("versions").join(&item.version).join(format!("{}.json", item.version))).map_err(e2s)?).map_err(e2s)?;
    let major = meta["javaVersion"]["majorVersion"].as_u64().unwrap_or(8);
    let java = find_java(&root, major).ok_or_else(|| format!("Java {major} не знайдена."))?;
    run_client_installer(&root, &java, &installer, "Forge").await?;
    exact_profile(&root, &format!("{}-forge-{version}", item.version))
}

async fn install_neoforge(app: &AppHandle, item: &Instance) -> Result<String, String> {
    let mc_parts: Vec<&str> = item.version.split('.').collect();
    if mc_parts.len() < 2 { return Err("NeoForge не підтримує цю версію Minecraft.".into()); }
    let prefix = format!("{}.{}", mc_parts[1], mc_parts.get(2).copied().unwrap_or("0"));
    let client = http()?;
    emit(app, "NeoForge", 0, 0);
    let xml = client.get("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml")
        .send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.text().await.map_err(e2s)?;
    let mut candidates: Vec<String> = xml.split("<version>").skip(1).filter_map(|s| s.split("</version>").next())
        .filter(|v| v.starts_with(&format!("{prefix}.")) && valid_component(v)).map(str::to_string).collect();
    candidates.sort_by(|a,b| {
        let nums = |s: &str| s.split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
        nums(a).cmp(&nums(b))
    });
    let version = candidates.pop().ok_or_else(|| format!("NeoForge не має версії для Minecraft {}.", item.version))?;
    let url = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{version}/neoforge-{version}-installer.jar");
    let root = minecraft_root(app)?;
    let installer = root.join("installers").join(format!("neoforge-{version}-installer.jar"));
    let bytes = fetch_bytes(&client, &url).await?;
    write_verified(&installer, &bytes, None)?;
    let meta: Value = serde_json::from_slice(&fs::read(root.join("versions").join(&item.version).join(format!("{}.json", item.version))).map_err(e2s)?).map_err(e2s)?;
    let major = meta["javaVersion"]["majorVersion"].as_u64().unwrap_or(17);
    let java = find_java(&root, major).ok_or_else(|| format!("Java {major} не знайдена."))?;
    run_client_installer(&root, &java, &installer, "NeoForge").await?;
    exact_profile(&root, &format!("neoforge-{version}"))
}

pub async fn install_loader(app: &AppHandle, item: &Instance) -> Result<String, String> {
    match item.loader.as_str() {
        "Fabric" => install_fabric(app, item).await,
        "Forge" => install_forge(app, item).await,
        "NeoForge" => install_neoforge(app, item).await,
        _ => Ok(String::new()),
    }
}

// ---------- Fabric ----------

/// Installs the newest stable Fabric loader for the build's Minecraft version.
/// Returns the id of the created launcher profile.
pub async fn install_fabric(app: &AppHandle, item: &Instance) -> Result<String, String> {
    let client = http()?;
    emit(app, "Fabric", 0, 0);
    let loaders: Value = client
        .get(format!("https://meta.fabricmc.net/v2/versions/loader/{}", item.version))
        .send()
        .await
        .map_err(|e| format!("Не вдалося отримати версії Fabric: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Fabric не підтримує Minecraft {}: {e}", item.version))?
        .json()
        .await
        .map_err(e2s)?;
    let entries = loaders
        .as_array()
        .ok_or("Fabric повернув некоректний список версій")?;
    let chosen = entries
        .iter()
        .find(|v| v["loader"]["stable"].as_bool() == Some(true))
        .or_else(|| entries.first())
        .ok_or("Для цієї версії Minecraft немає сумісного Fabric")?;
    let loader_version = chosen["loader"]["version"]
        .as_str()
        .ok_or("У відповіді Fabric відсутній номер версії")?
        .to_string();
    if !valid_component(&loader_version) {
        return Err("Fabric повернув некоректну версію".into());
    }
    let profile_url = format!(
        "https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json",
        item.version, loader_version
    );
    let profile_bytes = fetch_bytes(&client, &profile_url).await?;
    let mut profile: Value = serde_json::from_slice(&profile_bytes)
        .map_err(|e| format!("Некоректний профіль Fabric: {e}"))?;

    let root = minecraft_root(app)?;
    let libs_dir = root.join("libraries");
    let mut tasks: Vec<Task> = Vec::new();
    {
        let libs = profile["libraries"]
            .as_array_mut()
            .ok_or("Профіль Fabric не містить бібліотек")?;
        for lib in libs.iter_mut() {
            // Fabric uses plain Maven coordinates instead of Mojang's "downloads" block.
            let coordinate = lib["name"]
                .as_str()
                .ok_or("Бібліотека Fabric не має Maven-координат")?
                .to_string();
            let (coord, extension) = match coordinate.split_once('@') {
                Some((a, b)) => (a.to_string(), b.to_string()),
                None => (coordinate.clone(), "jar".to_string()),
            };
            let parts: Vec<&str> = coord.split(':').collect();
            if parts.len() < 3 || parts.len() > 4 {
                return Err(format!("Некоректні Maven-координати Fabric: {coordinate}"));
            }
            let classifier = if parts.len() == 4 {
                format!("-{}", parts[3])
            } else {
                String::new()
            };
            let path = format!(
                "{}/{}/{}/{}-{}{}.{}",
                parts[0].replace('.', "/"),
                parts[1],
                parts[2],
                parts[1],
                parts[2],
                classifier,
                extension
            );
            let target = join_safe(&libs_dir, &path)?;
            let base_url = lib["url"].as_str().unwrap_or("https://maven.fabricmc.net/");
            if !base_url.starts_with("https://") {
                return Err("Fabric повернув небезпечну адресу бібліотеки".into());
            }
            let url = format!("{}/{}", base_url.trim_end_matches('/'), path);
            tasks.push(Task {
                url: url.clone(),
                path: target,
                sha1: lib["sha1"].as_str().map(String::from),
            });
            lib["downloads"] = serde_json::json!({ "artifact": { "path": path, "url": url } });
        }
    }
    run_tasks(app, &client, "Fabric", tasks).await?;

    let profile_id = profile["id"]
        .as_str()
        .ok_or("Профіль Fabric не має ID")?
        .to_string();
    if !valid_component(&profile_id) {
        return Err("Fabric повернув небезпечний ID профілю".into());
    }
    let dir = root.join("versions").join(&profile_id);
    fs::create_dir_all(&dir).map_err(e2s)?;
    let bytes = serde_json::to_vec_pretty(&profile).map_err(e2s)?;
    write_verified(&dir.join(format!("{profile_id}.json")), &bytes, None)?;
    Ok(profile_id)
}
