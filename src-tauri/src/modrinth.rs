//! Modrinth discovery and one-click mod installation.
use crate::store::{e2s, instance_dir, find_instance, valid_component};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha1::Digest;
use std::{collections::{HashMap, HashSet}, fs, path::Path, time::{SystemTime, UNIX_EPOCH}};
use tauri::AppHandle;

const API: &str = "https://api.modrinth.com/v2";
const MAX_FILE: usize = 512 * 1024 * 1024;
const MAX_DEPENDENCIES: usize = 128;

#[derive(Clone, Serialize, Deserialize)]
pub struct ModrinthHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub follows: u64,
    pub author: String,
    pub date_published: String,
    pub date_modified: String,
    pub installed: bool,
}

#[derive(Clone, Serialize)]
pub struct LocalMod {
    pub filename: String,
    pub enabled: bool,
    pub size: u64,
}

fn loader_key(loader: &str) -> Result<&'static str, String> {
    match loader {
        "Fabric" => Ok("fabric"),
        "Forge" => Ok("forge"),
        "NeoForge" => Ok("neoforge"),
        _ => Err("Modrinth-моди можна встановлювати лише у збірку Fabric, Forge або NeoForge.".into()),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent("OffGridLauncher/0.9.0").build().map_err(e2s)
}

async fn get_json(c: &reqwest::Client, url: &str) -> Result<Value, String> {
    c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)
}

fn manifest_path(mods_dir: &Path) -> std::path::PathBuf { mods_dir.join(".offgrid-modrinth.json") }

#[derive(Clone, Serialize)]
pub struct ModUpdate {
    pub project_id: String,
    pub title: String,
    pub latest_version: String,
    pub current_files: Vec<String>,
    pub latest_files: Vec<String>,
}


fn read_manifest(mods_dir: &Path) -> HashMap<String, Vec<String>> {
    fs::read(manifest_path(mods_dir)).ok()
        .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_manifest(mods_dir: &Path, data: &HashMap<String, Vec<String>>) -> Result<(), String> {
    let path = manifest_path(mods_dir);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(data).map_err(e2s)?).map_err(e2s)?;
    fs::rename(tmp, path).map_err(e2s)
}

#[tauri::command]
pub async fn search_modrinth(
    app: AppHandle, id: String, query: String, sort: String, offset: u32
) -> Result<Vec<ModrinthHit>, String> {
    let item = find_instance(&app, &id)?;
    let loader = loader_key(&item.loader)?;
    let q = query.trim();
    if q.len() > 100 { return Err("Пошуковий запит задовгий.".into()); }
    let sort_key = match sort.as_str() {
        "downloads" => "downloads",
        "follows" => "follows",
        "newest" => "newest",
        "updated" => "updated",
        _ => "relevance",
    };
    let facets = json!([["project_type:mod"],[format!("versions:{}", item.version)],[format!("categories:{}", loader)]]).to_string();
    let c = client()?;
    let offset_text = offset.min(10000).to_string();
    let mut request = c.get(format!("{API}/search"))
        .query(&[("facets", facets.as_str()), ("index", sort_key), ("limit", "30"), ("offset", offset_text.as_str())]);
    if !q.is_empty() { request = request.query(&[("query", q)]); }
    let value: Value = request.send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let mods_dir = instance_dir(&app, &item)?.join("mods");
    let installed = read_manifest(&mods_dir);
    let local_names: Vec<String> = fs::read_dir(&mods_dir).ok().into_iter().flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();
    let hits = value["hits"].as_array().ok_or("Modrinth повернув некоректну відповідь")?;
    Ok(hits.iter().filter_map(|h| {
        let project_id = h["project_id"].as_str()?.to_string();
        let slug = h["slug"].as_str()?.to_string();
        let manual_match = local_names.iter().any(|n| n.contains(&slug.to_ascii_lowercase()));
        Some(ModrinthHit {
            installed: installed.contains_key(&project_id) || manual_match,
            project_id,
            slug: h["slug"].as_str()?.to_string(),
            title: h["title"].as_str()?.to_string(),
            description: h["description"].as_str().unwrap_or("").to_string(),
            icon_url: h["icon_url"].as_str().map(str::to_string),
            downloads: h["downloads"].as_u64().unwrap_or(0),
            follows: h["follows"].as_u64().unwrap_or(0),
            author: h["author"].as_str().unwrap_or("").to_string(),
            date_published: h["date_created"].as_str().unwrap_or("").to_string(),
            date_modified: h["date_modified"].as_str().unwrap_or("").to_string(),
        })
    }).collect())
}

async fn project_version(c: &reqwest::Client, project_id: &str, mc: &str, loader: &str) -> Result<Value, String> {
    let gv = json!([mc]).to_string();
    let ls = json!([loader]).to_string();
    let value: Value = c.get(format!("{API}/project/{project_id}/version"))
        .query(&[("game_versions", gv.as_str()), ("loaders", ls.as_str())])
        .send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    value.as_array().and_then(|a| a.first()).cloned().ok_or_else(|| format!("Немає сумісної версії моду для Minecraft {mc} ({loader})."))
}

async fn version_by_id(c: &reqwest::Client, id: &str) -> Result<Value, String> {
    get_json(c, &format!("{API}/version/{id}")).await
}

fn safe_filename(name: &str) -> Result<(), String> {
    let p = Path::new(name);
    if p.file_name().and_then(|x| x.to_str()) != Some(name) || name.contains("..") || !name.to_ascii_lowercase().ends_with(".jar") {
        return Err("Modrinth повернув некоректну назву файлу моду.".into());
    }
    Ok(())
}

async fn install_version(
    c: &reqwest::Client, version: &Value, mods_dir: &Path,
    done: &mut HashSet<String>, files_by_project: &mut HashMap<String, Vec<String>>,
    mc: &str, loader: &str
) -> Result<usize, String> {
    let vid = version["id"].as_str().ok_or("Версія моду не має ID")?.to_string();
    if done.contains(&vid) { return Ok(0); }
    if done.len() >= MAX_DEPENDENCIES { return Err("У цього моду надто багато залежностей (ліміт 128).".into()); }
    done.insert(vid.clone());
    let mut count = 0;
    if let Some(deps) = version["dependencies"].as_array() {
        for dep in deps {
            if dep["dependency_type"].as_str() != Some("required") { continue; }
            let dep_version = if let Some(vid) = dep["version_id"].as_str() {
                version_by_id(c, vid).await?
            } else if let Some(pid) = dep["project_id"].as_str() {
                project_version(c, pid, mc, loader).await?
            } else { continue };
            let game_ok = dep_version["game_versions"].as_array().map(|a| a.iter().any(|v| v.as_str() == Some(mc))).unwrap_or(false);
            let loader_ok = dep_version["loaders"].as_array().map(|a| a.iter().any(|v| v.as_str() == Some(loader))).unwrap_or(false);
            if !game_ok || !loader_ok { return Err("Обов’язкова залежність несумісна з версією Minecraft або завантажувачем.".into()); }
            count += Box::pin(install_version(c, &dep_version, mods_dir, done, files_by_project, mc, loader)).await?;
        }
    }
    let files = version["files"].as_array().ok_or("У версії моду немає файлів")?;
    let file = files.iter().find(|f| f["primary"].as_bool() == Some(true)).or_else(|| files.first()).ok_or("Файл моду не знайдено")?;
    let name = file["filename"].as_str().ok_or("Файл не має назви")?;
    safe_filename(name)?;
    let url = file["url"].as_str().ok_or("Файл не має URL")?;
    if !url.starts_with("https://") { return Err("Modrinth повернув небезпечне посилання.".into()); }
    let size = file["size"].as_u64().unwrap_or(0);
    if size > MAX_FILE as u64 { return Err(format!("Файл {name} завеликий (ліміт 512 MB).")); }
    let target = mods_dir.join(name);
    if !target.exists() {
        let response = c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?;
        if response.content_length().map(|n| n > MAX_FILE as u64).unwrap_or(false) { return Err(format!("Файл {name} перевищує ліміт 512 MB.")); }
        let bytes = response.bytes().await.map_err(e2s)?;
        if bytes.len() > MAX_FILE { return Err("Завантажений файл перевищує ліміт 512 MB.".into()); }
        if let Some(expected) = file["hashes"]["sha1"].as_str() {
            let got = format!("{:x}", sha1::Sha1::digest(&bytes));
            if !got.eq_ignore_ascii_case(expected) { return Err(format!("Перевірка SHA-1 не пройдена для {name}.")); }
        }
        let temp = target.with_extension("jar.offgrid-tmp");
        fs::write(&temp, &bytes).map_err(e2s)?;
        fs::rename(&temp, &target).map_err(e2s)?;
        count += 1;
    }
    if let Some(pid) = version["project_id"].as_str() {
        files_by_project.entry(pid.to_string()).or_default().push(name.to_string());
    }
    Ok(count)
}

#[tauri::command]
pub async fn install_modrinth_project(app: AppHandle, id: String, project_id: String) -> Result<String, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item = find_instance(&app, &id)?;
    let loader = loader_key(&item.loader)?;
    let c = client()?;
    let version = project_version(&c, &project_id, &item.version, loader).await?;
    let mods_dir = instance_dir(&app, &item)?.join("mods");
    fs::create_dir_all(&mods_dir).map_err(e2s)?;
    if read_manifest(&mods_dir).contains_key(&project_id) {
        return Ok("Цей мод уже встановлений у збірці.".into());
    }
    let mut visited = HashSet::new();
    let mut file_map = HashMap::new();
    let count = install_version(&c, &version, &mods_dir, &mut visited, &mut file_map, &item.version, loader).await?;
    let mut manifest = read_manifest(&mods_dir);
    for (pid, names) in file_map { manifest.entry(pid).or_default().extend(names); }
    write_manifest(&mods_dir, &manifest)?;
    Ok(if count == 0 { "Мод і його залежності вже встановлені.".into() } else { format!("Встановлено {count} файл(и) моду та обов’язкових залежностей.") })
}


#[tauri::command]
pub async fn check_mod_updates(app: AppHandle, id: String) -> Result<Vec<ModUpdate>, String> {
    let item = find_instance(&app, &id)?;
    let loader = loader_key(&item.loader)?;
    let mods_dir = instance_dir(&app, &item)?.join("mods");
    let manifest = read_manifest(&mods_dir);
    if manifest.is_empty() {
        return Ok(Vec::new());
    }
    let c = client()?;
    let mut updates = Vec::new();
    for (project_id, current_files) in manifest {
        let latest = match project_version(&c, &project_id, &item.version, loader).await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let latest_files = latest["files"].as_array().map(|files| files.iter()
            .filter_map(|f| f["filename"].as_str().map(str::to_string))
            .collect::<Vec<_>>()).unwrap_or_default();
        if latest_files.is_empty() { continue; }
        let mut current_sorted = current_files.clone();
        let mut latest_sorted = latest_files.clone();
        current_sorted.sort();
        latest_sorted.sort();
        if current_sorted == latest_sorted { continue; }
        let project = get_json(&c, &format!("{API}/project/{project_id}")).await.ok();
        let title = project.as_ref().and_then(|p| p["title"].as_str())
            .unwrap_or(&project_id).to_string();
        let latest_version = latest["name"].as_str().or_else(|| latest["version_number"].as_str())
            .unwrap_or("Нова версія").to_string();
        updates.push(ModUpdate { project_id, title, latest_version, current_files, latest_files });
    }
    Ok(updates)
}


#[derive(Clone, Serialize)]
pub struct DependencyIssue {
    pub mod_title: String,
    pub dependency_title: String,
    pub status: String,
    pub detail: String,
}

#[tauri::command]
pub async fn check_mod_dependencies(app: AppHandle, id: String) -> Result<Vec<DependencyIssue>, String> {
    let item = find_instance(&app, &id)?;
    let loader = loader_key(&item.loader)?;
    let root = instance_dir(&app, &item)?;
    let mods_dir = root.join("mods");
    let disabled_dir = root.join("disabled-mods");
    let manifest = read_manifest(&mods_dir);
    let mut installed_files = HashSet::new();
    for dir in [&mods_dir, &disabled_dir] {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    if let Some(name) = entry.file_name().to_str() {
                        if name.to_ascii_lowercase().ends_with(".jar") { installed_files.insert(name.to_string()); }
                    }
                }
            }
        }
    }
    let c = client()?;
    let mut issues = Vec::new();
    for (project_id, _) in manifest {
        let version = match project_version(&c, &project_id, &item.version, loader).await { Ok(v) => v, Err(_) => continue };
        let project = get_json(&c, &format!("{API}/project/{project_id}")).await.ok();
        let mod_title = project.as_ref().and_then(|p| p["title"].as_str()).unwrap_or(&project_id).to_string();
        if let Some(deps) = version["dependencies"].as_array() {
            for dep in deps {
                if dep["dependency_type"].as_str() != Some("required") { continue; }
                let dep_version_result = if let Some(vid) = dep["version_id"].as_str() {
                    version_by_id(&c, vid).await
                } else if let Some(pid) = dep["project_id"].as_str() {
                    project_version(&c, pid, &item.version, loader).await
                } else {
                    issues.push(DependencyIssue { mod_title: mod_title.clone(), dependency_title: "Невідома залежність".into(), status: "unknown".into(), detail: "Modrinth не надав ID залежності; автоматично перевірити її неможливо.".into() });
                    continue;
                };
                let dep_version = match dep_version_result {
                    Ok(v) => v,
                    Err(err) => {
                        let pid = dep["project_id"].as_str().unwrap_or("невідомий проєкт");
                        let p = get_json(&c, &format!("{API}/project/{pid}")).await.ok();
                        let title = p.as_ref().and_then(|x| x["title"].as_str()).unwrap_or(pid).to_string();
                        issues.push(DependencyIssue { mod_title: mod_title.clone(), dependency_title: title, status: "incompatible".into(), detail: format!("Не знайдено сумісної версії для Minecraft {} та {}: {}", item.version, loader, err) });
                        continue;
                    }
                };
                let game_ok = dep_version["game_versions"].as_array().map(|a| a.iter().any(|v| v.as_str() == Some(item.version.as_str()))).unwrap_or(false);
                let loader_ok = dep_version["loaders"].as_array().map(|a| a.iter().any(|v| v.as_str() == Some(loader))).unwrap_or(false);
                let dep_files = dep_version["files"].as_array().map(|a| a.iter().filter_map(|f| f["filename"].as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
                let dep_title = if let Some(pid) = dep_version["project_id"].as_str() {
                    get_json(&c, &format!("{API}/project/{pid}")).await.ok().and_then(|p| p["title"].as_str().map(str::to_string)).unwrap_or_else(|| pid.to_string())
                } else { dep_version["name"].as_str().unwrap_or("Обов'язкова бібліотека").to_string() };
                if !game_ok || !loader_ok {
                    issues.push(DependencyIssue { mod_title: mod_title.clone(), dependency_title: dep_title, status: "incompatible".into(), detail: "Метадані залежності не відповідають версії Minecraft або завантажувачу цієї збірки.".into() });
                } else if !dep_files.iter().any(|f| installed_files.contains(f)) {
                    issues.push(DependencyIssue { mod_title: mod_title.clone(), dependency_title: dep_title, status: "missing".into(), detail: "Обов'язковий файл залежності не знайдений у папках mods або disabled-mods.".into() });
                }
            }
        }
    }
    Ok(issues)
}

#[tauri::command]
pub async fn update_modrinth_project(app: AppHandle, id: String, project_id: String) -> Result<String, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item = find_instance(&app, &id)?;
    let loader = loader_key(&item.loader)?;
    let root = instance_dir(&app, &item)?;
    let mods_dir = root.join("mods");
    fs::create_dir_all(&mods_dir).map_err(e2s)?;
    let c = client()?;
    let version = project_version(&c, &project_id, &item.version, loader).await?;

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(e2s)?.as_secs();
    let staging = root.join(format!(".offgrid-update-staging-{stamp}"));
    if staging.exists() { fs::remove_dir_all(&staging).map_err(e2s)?; }
    fs::create_dir_all(&staging).map_err(e2s)?;

    let mut visited = HashSet::new();
    let mut files_by_project = HashMap::new();
    let install_result = install_version(&c, &version, &staging, &mut visited, &mut files_by_project, &item.version, loader).await;
    if let Err(err) = install_result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    let mut manifest = read_manifest(&mods_dir);
    let old_files = manifest.get(&project_id).cloned().unwrap_or_default();
    let new_files = files_by_project.get(&project_id).cloned().unwrap_or_default();
    let backup_dir = root.join(".offgrid-backups").join(stamp.to_string());
    fs::create_dir_all(&backup_dir).map_err(e2s)?;

    // Preserve replaced files before copying staged versions into the live mods folder.
    for entry in fs::read_dir(&staging).map_err(e2s)? {
        let entry = entry.map_err(e2s)?;
        if !entry.file_type().map_err(e2s)?.is_file() { continue; }
        let filename = entry.file_name();
        let target = mods_dir.join(&filename);
        if target.exists() {
            let backup = backup_dir.join(&filename);
            if backup.exists() { fs::remove_file(&backup).map_err(e2s)?; }
            fs::rename(&target, &backup).map_err(e2s)?;
        }
        fs::rename(entry.path(), &target).map_err(e2s)?;
    }

    // Remove obsolete files belonging only to this project; keep files shared by another tracked project.
    for filename in old_files {
        if new_files.contains(&filename) { continue; }
        let referenced_elsewhere = manifest.iter().any(|(pid, files)| pid != &project_id && files.contains(&filename));
        if !referenced_elsewhere {
            let old_path = mods_dir.join(&filename);
            if old_path.is_file() {
                let backup = backup_dir.join(&filename);
                if !backup.exists() { fs::rename(&old_path, backup).map_err(e2s)?; }
            }
        }
    }

    for (pid, names) in files_by_project {
        manifest.insert(pid, names);
    }
    write_manifest(&mods_dir, &manifest)?;
    let _ = fs::remove_dir_all(&staging);
    Ok(format!("Мод оновлено. Резервна копія попередніх файлів: .offgrid-backups/{stamp}"))
}

#[tauri::command]
pub fn list_instance_mods(app: AppHandle, id: String) -> Result<Vec<LocalMod>, String> {
    let item = find_instance(&app, &id)?;
    let root = instance_dir(&app, &item)?;
    let mods_dir = root.join("mods");
    let disabled_dir = root.join("disabled-mods");
    fs::create_dir_all(&mods_dir).map_err(e2s)?;
    fs::create_dir_all(&disabled_dir).map_err(e2s)?;
    // Migrate legacy *.jar.disabled files from older OffGrid releases.
    for entry in fs::read_dir(&mods_dir).map_err(e2s)? {
        let entry = entry.map_err(e2s)?;
        if !entry.file_type().map_err(e2s)?.is_file() { continue; }
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(original) = name.strip_suffix(".jar.disabled") {
            let target_name = format!("{original}.jar");
            let target = disabled_dir.join(&target_name);
            if !target.exists() { fs::rename(entry.path(), target).map_err(e2s)?; }
        }
    }
    let mut out = Vec::new();
    for (dir, enabled) in [(&mods_dir, true), (&disabled_dir, false)] {
        if !dir.exists() { continue; }
        for entry in fs::read_dir(dir).map_err(e2s)? {
            let entry = entry.map_err(e2s)?;
            if !entry.file_type().map_err(e2s)?.is_file() { continue; }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".jar") { continue; }
            let size = entry.metadata().map_err(e2s)?.len();
            out.push(LocalMod { filename: name, enabled, size });
        }
    }
    out.sort_by(|a,b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(out)
}

fn checked_mod_path(app: &AppHandle, id: &str, filename: &str) -> Result<std::path::PathBuf, String> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') || filename.contains("..")
        || !filename.to_ascii_lowercase().ends_with(".jar") {
        return Err("Некоректна назва файлу моду.".into());
    }
    let item = find_instance(app, id)?;
    let root = instance_dir(app, &item)?;
    let enabled = root.join("mods").join(filename);
    let disabled = root.join("disabled-mods").join(filename);
    if enabled.is_file() { Ok(enabled) }
    else if disabled.is_file() { Ok(disabled) }
    else { Ok(enabled) }
}

#[tauri::command]
pub fn set_mod_enabled(app: AppHandle, id: String, filename: String, enabled: bool) -> Result<(), String> {
    let source = checked_mod_path(&app, &id, &filename)?;
    if !source.is_file() { return Err("Файл моду не знайдено.".into()); }
    let item = find_instance(&app, &id)?;
    let root = instance_dir(&app, &item)?;
    let target_dir = if enabled { root.join("mods") } else { root.join("disabled-mods") };
    fs::create_dir_all(&target_dir).map_err(e2s)?;
    let target = target_dir.join(&filename);
    if target.exists() { return Err("Файл з такою назвою вже існує.".into()); }
    fs::rename(source, target).map_err(e2s)
}

#[tauri::command]
pub fn remove_instance_mod(app: AppHandle, id: String, filename: String) -> Result<(), String> {
    let path = checked_mod_path(&app, &id, &filename)?;
    if !path.is_file() { return Err("Файл моду не знайдено.".into()); }
    fs::remove_file(&path).map_err(e2s)?;
    let item = find_instance(&app, &id)?;
    let mods_dir = instance_dir(&app, &item)?.join("mods");
    let mut manifest = read_manifest(&mods_dir);
    let normalized = filename.strip_suffix(".disabled").unwrap_or(&filename);
    manifest.retain(|_, names| { names.retain(|n| n != normalized); !names.is_empty() });
    write_manifest(&mods_dir, &manifest)
}


#[tauri::command]
pub async fn remove_modrinth_project(app: AppHandle, id: String, project_id: String) -> Result<(), String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item = find_instance(&app, &id)?;
    let instance_root = instance_dir(&app, &item)?;
    let mods_dir = instance_root.join("mods");
    let disabled_dir = instance_root.join("disabled-mods");
    let mut manifest = read_manifest(&mods_dir);
    if let Some(names) = manifest.remove(&project_id) {
        let still_used: HashSet<String> = manifest.values().flatten().cloned().collect();
        for name in names {
            safe_filename(&name)?;
            if !still_used.contains(&name) {
                for dir in [&mods_dir, &disabled_dir] {
                    let path = dir.join(&name);
                    if path.is_file() { fs::remove_file(path).map_err(e2s)?; }
                }
            }
        }
        return write_manifest(&mods_dir, &manifest);
    }

    // Fallback for a manually copied JAR whose filename contains the Modrinth slug.
    let c = client()?;
    let project = get_json(&c, &format!("{API}/project/{project_id}")).await?;
    let slug = project["slug"].as_str().ok_or("Не вдалося визначити назву проєкту Modrinth")?.to_ascii_lowercase();
    let mut removed = false;
    for entry in fs::read_dir(&mods_dir).map_err(e2s)? {
        let entry = entry.map_err(e2s)?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.to_ascii_lowercase().contains(&slug) && (name.to_ascii_lowercase().ends_with(".jar") || name.to_ascii_lowercase().ends_with(".jar.disabled")) {
            fs::remove_file(entry.path()).map_err(e2s)?;
            removed = true;
        }
    }
    if removed { Ok(()) } else { Err("Не вдалося однозначно визначити JAR цього моду. Видали його у вкладці «Модифікації».".into()) }
}


// Shader packs are Modrinth projects of type "shader", installed as ZIP files
// in the instance's shaderpacks directory (not as mods in /mods).
fn shader_manifest_path(dir: &Path) -> std::path::PathBuf { dir.join(".offgrid-shaders.json") }
fn read_shader_manifest(dir: &Path) -> HashMap<String, Vec<String>> {
    fs::read(shader_manifest_path(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write_shader_manifest(dir: &Path, data: &HashMap<String, Vec<String>>) -> Result<(), String> {
    let path = shader_manifest_path(dir);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(data).map_err(e2s)?).map_err(e2s)?;
    fs::rename(tmp, path).map_err(e2s)
}
fn safe_shader_filename(name: &str) -> Result<(), String> {
    let p = Path::new(name);
    if p.file_name().and_then(|x| x.to_str()) != Some(name) || name.contains("..") || !name.to_ascii_lowercase().ends_with(".zip") {
        return Err("Modrinth повернув некоректну назву шейдерпака.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn search_modrinth_shaders(
    app: AppHandle, id: String, query: String, sort: String, offset: u32
) -> Result<Vec<ModrinthHit>, String> {
    let item = find_instance(&app, &id)?;
    let q = query.trim();
    if q.len() > 100 { return Err("Пошуковий запит задовгий.".into()); }
    let sort_key = match sort.as_str() {
        "downloads" => "downloads", "follows" => "follows", "newest" => "newest",
        "updated" => "updated", _ => "relevance",
    };
    let facets = json!([["project_type:shader"],[format!("versions:{}", item.version)]]).to_string();
    let c = client()?;
    let offset_text = offset.min(10000).to_string();
    let mut request = c.get(format!("{API}/search"))
        .query(&[("facets", facets.as_str()), ("index", sort_key), ("limit", "30"), ("offset", offset_text.as_str())]);
    if !q.is_empty() { request = request.query(&[("query", q)]); }
    let value: Value = request.send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let dir = instance_dir(&app, &item)?.join("shaderpacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let installed = read_shader_manifest(&dir);
    let names: Vec<String> = fs::read_dir(&dir).ok().into_iter().flatten().filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let hits = value["hits"].as_array().ok_or("Modrinth повернув некоректну відповідь")?;
    Ok(hits.iter().filter_map(|h| {
        let project_id = h["project_id"].as_str()?.to_string();
        let slug = h["slug"].as_str()?.to_string();
        let manual = names.iter().any(|n| n.contains(&slug.to_ascii_lowercase()));
        Some(ModrinthHit {
            installed: installed.contains_key(&project_id) || manual,
            project_id, slug,
            title: h["title"].as_str()?.to_string(),
            description: h["description"].as_str().unwrap_or("").to_string(),
            icon_url: h["icon_url"].as_str().map(str::to_string),
            downloads: h["downloads"].as_u64().unwrap_or(0),
            follows: h["follows"].as_u64().unwrap_or(0),
            author: h["author"].as_str().unwrap_or("").to_string(),
            date_published: h["date_created"].as_str().unwrap_or("").to_string(),
            date_modified: h["date_modified"].as_str().unwrap_or("").to_string(),
        })
    }).collect())
}

#[tauri::command]
pub async fn install_modrinth_shader(app: AppHandle, id: String, project_id: String) -> Result<String, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item = find_instance(&app, &id)?;
    let c = client()?;
    let gv = json!([item.version]).to_string();
    let versions: Value = c.get(format!("{API}/project/{project_id}/version"))
        .query(&[("game_versions", gv.as_str())])
        .send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let version = versions.as_array().and_then(|a| a.first()).ok_or("Немає сумісної версії шейдера для цієї версії Minecraft.")?;
    let file = version["files"].as_array().and_then(|a| a.iter().find(|f| f["primary"].as_bool()==Some(true)).or_else(|| a.first())).ok_or("Файл шейдера не знайдено")?;
    let name = file["filename"].as_str().ok_or("Файл шейдера без назви")?;
    safe_shader_filename(name)?;
    let url = file["url"].as_str().ok_or("Файл шейдера без URL")?;
    if !url.starts_with("https://") { return Err("Modrinth повернув небезпечне посилання.".into()); }
    if file["size"].as_u64().unwrap_or(0) > MAX_FILE as u64 { return Err("Шейдерпак перевищує ліміт 512 MB.".into()); }
    let dir = instance_dir(&app, &item)?.join("shaderpacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let target = dir.join(name);
    if !target.exists() {
        let bytes = c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.bytes().await.map_err(e2s)?;
        if bytes.len() > MAX_FILE { return Err("Шейдерпак перевищує ліміт 512 MB.".into()); }
        if let Some(expected) = file["hashes"]["sha1"].as_str() {
            let got = format!("{:x}", sha1::Sha1::digest(&bytes));
            if !got.eq_ignore_ascii_case(expected) { return Err("Перевірка SHA-1 шейдерпака не пройдена.".into()); }
        }
        let tmp = target.with_extension("zip.offgrid-tmp");
        fs::write(&tmp, &bytes).map_err(e2s)?;
        fs::rename(tmp, &target).map_err(e2s)?;
    }
    let mut manifest = read_shader_manifest(&dir);
    manifest.entry(project_id).or_default().push(name.to_string());
    write_shader_manifest(&dir, &manifest)?;
    Ok(format!("Шейдерпак «{name}» встановлено. Для використання потрібен сумісний shader loader (наприклад Iris або OptiFine)."))
}

#[tauri::command]
pub fn list_instance_shaders(app: AppHandle, id: String) -> Result<Vec<LocalMod>, String> {
    let item = find_instance(&app, &id)?;
    let dir = instance_dir(&app, &item)?.join("shaderpacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let mut out=Vec::new();
    for entry in fs::read_dir(&dir).map_err(e2s)? {
        let e=entry.map_err(e2s)?;
        if !e.file_type().map_err(e2s)?.is_file() { continue; }
        let name=e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !(name.to_ascii_lowercase().ends_with(".zip") || name.to_ascii_lowercase().ends_with(".zip.disabled")) { continue; }
        out.push(LocalMod { enabled:name.to_ascii_lowercase().ends_with(".zip"), size:e.metadata().map_err(e2s)?.len(), filename:name });
    }
    out.sort_by(|a,b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(out)
}

#[tauri::command]
pub fn set_shader_enabled(app: AppHandle, id: String, filename: String, enabled: bool) -> Result<(), String> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') || filename.contains("..") { return Err("Некоректна назва шейдерпака.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("shaderpacks");
    let source=dir.join(&filename);
    if !source.is_file() { return Err("Файл шейдерпака не знайдено.".into()); }
    let target_name=if enabled { filename.strip_suffix(".disabled").ok_or("Шейдерпак уже увімкнений.")?.to_string() }
        else { if !filename.to_ascii_lowercase().ends_with(".zip") { return Err("Шейдерпак уже вимкнений.".into()); } format!("{filename}.disabled") };
    let target=dir.join(target_name);
    if target.exists() { return Err("Файл із такою назвою вже існує.".into()); }
    fs::rename(source,target).map_err(e2s)
}

#[tauri::command]
pub fn remove_instance_shader(app: AppHandle, id: String, filename: String) -> Result<(), String> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') || filename.contains("..") { return Err("Некоректна назва шейдерпака.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("shaderpacks");
    let path=dir.join(&filename);
    if !path.is_file() { return Err("Файл шейдерпака не знайдено.".into()); }
    fs::remove_file(&path).map_err(e2s)?;
    let normalized=filename.strip_suffix(".disabled").unwrap_or(&filename);
    let mut manifest=read_shader_manifest(&dir);
    manifest.retain(|_,names| { names.retain(|n| n != normalized); !names.is_empty() });
    write_shader_manifest(&dir,&manifest)
}


#[tauri::command]
pub fn remove_modrinth_shader(app: AppHandle, id: String, project_id: String) -> Result<(), String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("shaderpacks");
    let mut manifest=read_shader_manifest(&dir);
    let names=manifest.remove(&project_id).ok_or("Цей шейдерпак не відстежується як встановлений через Modrinth.")?;
    let still_used: HashSet<String>=manifest.values().flatten().cloned().collect();
    for name in names {
        safe_shader_filename(&name)?;
        if !still_used.contains(&name) {
            for candidate in [&name, &format!("{name}.disabled")] {
                let path=dir.join(candidate);
                if path.is_file() { fs::remove_file(path).map_err(e2s)?; }
            }
        }
    }
    write_shader_manifest(&dir,&manifest)
}


// Resource packs use the same safe Modrinth download and manifest flow as shader packs.
// Shader packs are Modrinth projects of type "shader", installed as ZIP files
// in the instance's resourcepacks directory (not as mods in /mods).
fn resourcepack_manifest_path(dir: &Path) -> std::path::PathBuf { dir.join(".offgrid-resourcepacks.json") }
fn read_resourcepack_manifest(dir: &Path) -> HashMap<String, Vec<String>> {
    fs::read(resourcepack_manifest_path(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write_resourcepack_manifest(dir: &Path, data: &HashMap<String, Vec<String>>) -> Result<(), String> {
    let path = resourcepack_manifest_path(dir);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(data).map_err(e2s)?).map_err(e2s)?;
    fs::rename(tmp, path).map_err(e2s)
}
fn safe_resourcepack_filename(name: &str) -> Result<(), String> {
    let p = Path::new(name);
    if p.file_name().and_then(|x| x.to_str()) != Some(name) || name.contains("..") || !name.to_ascii_lowercase().ends_with(".zip") {
        return Err("Modrinth повернув некоректну назву ресурспака.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn search_modrinth_resourcepacks(
    app: AppHandle, id: String, query: String, sort: String, offset: u32
) -> Result<Vec<ModrinthHit>, String> {
    let item = find_instance(&app, &id)?;
    let q = query.trim();
    if q.len() > 100 { return Err("Пошуковий запит задовгий.".into()); }
    let sort_key = match sort.as_str() {
        "downloads" => "downloads", "follows" => "follows", "newest" => "newest",
        "updated" => "updated", _ => "relevance",
    };
    let facets = json!([["project_type:resourcepack"],[format!("versions:{}", item.version)]]).to_string();
    let c = client()?;
    let offset_text = offset.min(10000).to_string();
    let mut request = c.get(format!("{API}/search"))
        .query(&[("facets", facets.as_str()), ("index", sort_key), ("limit", "30"), ("offset", offset_text.as_str())]);
    if !q.is_empty() { request = request.query(&[("query", q)]); }
    let value: Value = request.send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let dir = instance_dir(&app, &item)?.join("resourcepacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let installed = read_resourcepack_manifest(&dir);
    let names: Vec<String> = fs::read_dir(&dir).ok().into_iter().flatten().filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let hits = value["hits"].as_array().ok_or("Modrinth повернув некоректну відповідь")?;
    Ok(hits.iter().filter_map(|h| {
        let project_id = h["project_id"].as_str()?.to_string();
        let slug = h["slug"].as_str()?.to_string();
        let manual = names.iter().any(|n| n.contains(&slug.to_ascii_lowercase()));
        Some(ModrinthHit {
            installed: installed.contains_key(&project_id) || manual,
            project_id, slug,
            title: h["title"].as_str()?.to_string(),
            description: h["description"].as_str().unwrap_or("").to_string(),
            icon_url: h["icon_url"].as_str().map(str::to_string),
            downloads: h["downloads"].as_u64().unwrap_or(0),
            follows: h["follows"].as_u64().unwrap_or(0),
            author: h["author"].as_str().unwrap_or("").to_string(),
            date_published: h["date_created"].as_str().unwrap_or("").to_string(),
            date_modified: h["date_modified"].as_str().unwrap_or("").to_string(),
        })
    }).collect())
}

#[tauri::command]
pub async fn install_modrinth_resourcepack(app: AppHandle, id: String, project_id: String) -> Result<String, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item = find_instance(&app, &id)?;
    let c = client()?;
    let gv = json!([item.version]).to_string();
    let versions: Value = c.get(format!("{API}/project/{project_id}/version"))
        .query(&[("game_versions", gv.as_str())])
        .send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let version = versions.as_array().and_then(|a| a.first()).ok_or("Немає сумісної версії ресурспака для цієї версії Minecraft.")?;
    let file = version["files"].as_array().and_then(|a| a.iter().find(|f| f["primary"].as_bool()==Some(true)).or_else(|| a.first())).ok_or("Файл ресурспака не знайдено")?;
    let name = file["filename"].as_str().ok_or("Файл ресурспака без назви")?;
    safe_resourcepack_filename(name)?;
    let url = file["url"].as_str().ok_or("Файл ресурспака без URL")?;
    if !url.starts_with("https://") { return Err("Modrinth повернув небезпечне посилання.".into()); }
    if file["size"].as_u64().unwrap_or(0) > MAX_FILE as u64 { return Err("Шейдерпак перевищує ліміт 512 MB.".into()); }
    let dir = instance_dir(&app, &item)?.join("resourcepacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let target = dir.join(name);
    if !target.exists() {
        let bytes = c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.bytes().await.map_err(e2s)?;
        if bytes.len() > MAX_FILE { return Err("Шейдерпак перевищує ліміт 512 MB.".into()); }
        if let Some(expected) = file["hashes"]["sha1"].as_str() {
            let got = format!("{:x}", sha1::Sha1::digest(&bytes));
            if !got.eq_ignore_ascii_case(expected) { return Err("Перевірка SHA-1 ресурспака не пройдена.".into()); }
        }
        let tmp = target.with_extension("zip.offgrid-tmp");
        fs::write(&tmp, &bytes).map_err(e2s)?;
        fs::rename(tmp, &target).map_err(e2s)?;
    }
    let mut manifest = read_resourcepack_manifest(&dir);
    manifest.entry(project_id).or_default().push(name.to_string());
    write_resourcepack_manifest(&dir, &manifest)?;
    Ok(format!("Шейдерпак «{name}» встановлено. Для використання потрібен сумісний resource pack support (наприклад Iris або OptiFine)."))
}

#[tauri::command]
pub fn list_instance_resourcepacks(app: AppHandle, id: String) -> Result<Vec<LocalMod>, String> {
    let item = find_instance(&app, &id)?;
    let dir = instance_dir(&app, &item)?.join("resourcepacks");
    fs::create_dir_all(&dir).map_err(e2s)?;
    let mut out=Vec::new();
    for entry in fs::read_dir(&dir).map_err(e2s)? {
        let e=entry.map_err(e2s)?;
        if !e.file_type().map_err(e2s)?.is_file() { continue; }
        let name=e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !(name.to_ascii_lowercase().ends_with(".zip") || name.to_ascii_lowercase().ends_with(".zip.disabled")) { continue; }
        out.push(LocalMod { enabled:name.to_ascii_lowercase().ends_with(".zip"), size:e.metadata().map_err(e2s)?.len(), filename:name });
    }
    out.sort_by(|a,b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(out)
}

#[tauri::command]
pub fn set_resourcepack_enabled(app: AppHandle, id: String, filename: String, enabled: bool) -> Result<(), String> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') || filename.contains("..") { return Err("Некоректна назва ресурспака.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("resourcepacks");
    let source=dir.join(&filename);
    if !source.is_file() { return Err("Файл ресурспака не знайдено.".into()); }
    let target_name=if enabled { filename.strip_suffix(".disabled").ok_or("Шейдерпак уже увімкнений.")?.to_string() }
        else { if !filename.to_ascii_lowercase().ends_with(".zip") { return Err("Шейдерпак уже вимкнений.".into()); } format!("{filename}.disabled") };
    let target=dir.join(target_name);
    if target.exists() { return Err("Файл із такою назвою вже існує.".into()); }
    fs::rename(source,target).map_err(e2s)
}

#[tauri::command]
pub fn remove_instance_resourcepack(app: AppHandle, id: String, filename: String) -> Result<(), String> {
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') || filename.contains("..") { return Err("Некоректна назва ресурспака.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("resourcepacks");
    let path=dir.join(&filename);
    if !path.is_file() { return Err("Файл ресурспака не знайдено.".into()); }
    fs::remove_file(&path).map_err(e2s)?;
    let normalized=filename.strip_suffix(".disabled").unwrap_or(&filename);
    let mut manifest=read_resourcepack_manifest(&dir);
    manifest.retain(|_,names| { names.retain(|n| n != normalized); !names.is_empty() });
    write_resourcepack_manifest(&dir,&manifest)
}


#[tauri::command]
pub fn remove_modrinth_resourcepack(app: AppHandle, id: String, project_id: String) -> Result<(), String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let item=find_instance(&app,&id)?;
    let dir=instance_dir(&app,&item)?.join("resourcepacks");
    let mut manifest=read_resourcepack_manifest(&dir);
    let names=manifest.remove(&project_id).ok_or("Цей ресурспак не відстежується як встановлений через Modrinth.")?;
    let still_used: HashSet<String>=manifest.values().flatten().cloned().collect();
    for name in names {
        safe_resourcepack_filename(&name)?;
        if !still_used.contains(&name) {
            for candidate in [&name, &format!("{name}.disabled")] {
                let path=dir.join(candidate);
                if path.is_file() { fs::remove_file(path).map_err(e2s)?; }
            }
        }
    }
    write_resourcepack_manifest(&dir,&manifest)
}


#[derive(Clone, Serialize)]
pub struct ModrinthAssetVersion {
    pub version_id: String,
    pub name: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub version_type: String,
    pub date_published: String,
    pub downloads: u64,
    pub changelog: String,
}

#[derive(Clone, Serialize)]
pub struct ModrinthAssetDetails {
    pub project_id: String,
    pub icon_url: Option<String>,
    pub title: String,
    pub description: String,
    pub body: String,
    pub author: String,
    pub downloads: u64,
    pub follows: u64,
    pub date_created: String,
    pub date_modified: String,
    pub gallery: Vec<String>,
    pub game_versions: Vec<String>,
    pub license: String,
}

fn asset_version_from_value(v: &Value) -> ModrinthAssetVersion {
    ModrinthAssetVersion {
        version_id: v["id"].as_str().unwrap_or("").to_string(),
        name: v["name"].as_str().filter(|s| !s.is_empty()).unwrap_or_else(|| v["version_number"].as_str().unwrap_or("Версія")).to_string(),
        game_versions: v["game_versions"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        loaders: v["loaders"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        version_type: v["version_type"].as_str().unwrap_or("release").to_string(),
        date_published: v["date_published"].as_str().unwrap_or("").to_string(),
        downloads: v["downloads"].as_u64().unwrap_or(0),
        changelog: v["changelog"].as_str().unwrap_or("").to_string(),
    }
}

#[tauri::command]
pub async fn get_modrinth_asset_details(project_id: String) -> Result<ModrinthAssetDetails, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let c = client()?;
    let v = get_json(&c, &format!("{API}/project/{project_id}")).await?;
    let project_type = v["project_type"].as_str().unwrap_or("");
    if project_type != "shader" && project_type != "resourcepack" { return Err("Це не шейдер і не ресурспак Modrinth.".into()); }
    let mut author = "Невідомий автор".to_string();
    if let Some(team) = v["team"].as_str() {
        if let Ok(members) = get_json(&c, &format!("{API}/team/{team}")).await {
            if let Some(member) = members.as_array().and_then(|a| a.first()) {
                author = member["user"]["username"].as_str().unwrap_or("Невідомий автор").to_string();
            }
        }
    }
    let gallery = v["gallery"].as_array().into_iter().flatten().filter_map(|g| g["url"].as_str().or_else(|| g.as_str()).map(str::to_string)).collect();
    Ok(ModrinthAssetDetails {
        project_id, icon_url: v["icon_url"].as_str().map(str::to_string), title: v["title"].as_str().unwrap_or("Без назви").to_string(),
        description: v["description"].as_str().unwrap_or("").to_string(), body: v["body"].as_str().unwrap_or("").to_string(),
        author, downloads: v["downloads"].as_u64().unwrap_or(0), follows: v["followers"].as_u64().unwrap_or(0),
        date_created: v["published"].as_str().unwrap_or("").to_string(), date_modified: v["updated"].as_str().unwrap_or("").to_string(),
        gallery, game_versions: v["game_versions"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        license: v["license"]["name"].as_str().or_else(|| v["license"]["id"].as_str()).unwrap_or("Не вказано").to_string(),
    })
}

#[tauri::command]
pub async fn list_modrinth_asset_versions(project_id: String) -> Result<Vec<ModrinthAssetVersion>, String> {
    if !valid_component(&project_id) { return Err("Некоректний ID проєкту Modrinth.".into()); }
    let c = client()?;
    let values = get_json(&c, &format!("{API}/project/{project_id}/version?include_changelog=true")).await?;
    Ok(values.as_array().ok_or("Modrinth повернув некоректний список версій")?.iter().map(asset_version_from_value).collect())
}

#[tauri::command]
pub async fn install_modrinth_asset_version(app: AppHandle, id: String, project_id: String, version_id: String, asset_type: String) -> Result<String, String> {
    if !valid_component(&project_id) || !valid_component(&version_id) { return Err("Некоректний ID проєкту або версії.".into()); }
    if asset_type != "shader" && asset_type != "resourcepack" { return Err("Невідомий тип контенту.".into()); }
    let item = find_instance(&app, &id)?;
    let c = client()?;
    let version = get_json(&c, &format!("{API}/version/{version_id}")).await?;
    if version["project_id"].as_str() != Some(project_id.as_str()) { return Err("Вибрана версія не належить цьому проєкту.".into()); }
    let supported: Vec<String> = version["game_versions"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
    if !supported.iter().any(|v| v == &item.version) { return Err(format!("Ця версія контенту не сумісна з Minecraft {}.", item.version)); }
    let file = version["files"].as_array().and_then(|a| a.iter().find(|f| f["primary"].as_bool()==Some(true)).or_else(|| a.first())).ok_or("Файл версії не знайдено")?;
    let name = file["filename"].as_str().ok_or("Файл без назви")?;
    if asset_type == "shader" { safe_shader_filename(name)?; } else { safe_resourcepack_filename(name)?; }
    let url = file["url"].as_str().ok_or("Файл без URL")?;
    if !url.starts_with("https://") { return Err("Modrinth повернув небезпечне посилання.".into()); }
    if file["size"].as_u64().unwrap_or(0) > MAX_FILE as u64 { return Err("Файл перевищує ліміт 512 MB.".into()); }
    let folder = if asset_type == "shader" { "shaderpacks" } else { "resourcepacks" };
    let dir = instance_dir(&app, &item)?.join(folder);
    fs::create_dir_all(&dir).map_err(e2s)?;
    let target = dir.join(name);
    if target.exists() { return Err("Файл із такою назвою вже існує у збірці.".into()); }
    let bytes = c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.bytes().await.map_err(e2s)?;
    if bytes.len() > MAX_FILE { return Err("Файл перевищує ліміт 512 MB.".into()); }
    if let Some(expected) = file["hashes"]["sha1"].as_str() {
        let got = format!("{:x}", sha1::Sha1::digest(&bytes));
        if !got.eq_ignore_ascii_case(expected) { return Err("Перевірка SHA-1 не пройдена. Файл не встановлено.".into()); }
    }
    let tmp = target.with_extension("zip.offgrid-tmp");
    fs::write(&tmp, &bytes).map_err(e2s)?;
    fs::rename(tmp, &target).map_err(e2s)?;
    if asset_type == "shader" {
        let mut manifest = read_shader_manifest(&dir); manifest.entry(project_id).or_default().push(name.to_string()); write_shader_manifest(&dir, &manifest)?;
    } else {
        let mut manifest = read_resourcepack_manifest(&dir); manifest.entry(project_id).or_default().push(name.to_string()); write_resourcepack_manifest(&dir, &manifest)?;
    }
    Ok(format!("Версію «{}» встановлено у {folder}.", version["name"].as_str().unwrap_or(name)))
}
