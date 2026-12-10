//! Modrinth modpack catalog and .mrpack installation.
use crate::store::{add_instance, decorate, e2s, instance_dir, new_id, Instance};
use serde::Serialize;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{fs, io::{Cursor, Read}, path::{Component, Path}};
use tauri::AppHandle;
use zip::ZipArchive;

const API: &str = "https://api.modrinth.com/v2";
const MAX_ARCHIVE: usize = 1024 * 1024 * 1024;
const MAX_FILE: usize = 512 * 1024 * 1024;
const MAX_TOTAL: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Serialize, Clone)]
pub struct ModpackVersionHit {
    version_id: String,
    name: String,
    minecraft_version: String,
    loader: String,
    date_published: String,
}

#[derive(Serialize, Clone)]
pub struct ModpackHit {
    project_id: String, slug: String, title: String, description: String,
    icon_url: Option<String>, downloads: u64, follows: u64, author: String,
    date_published: String, date_modified: String, latest_version: String,
    versions: Vec<String>, categories: Vec<String>,
    available_versions: Vec<ModpackVersionHit>,
}

#[derive(Serialize)]
pub struct ModpackDetails {
    project_id: String, version_id: String, title: String, version_name: String,
    minecraft_version: String, loader: String, changelog: String,
    description: String, author: String, downloads: u64, follows: u64,
    date_published: String, date_modified: String, version_type: String,
    gallery: Vec<String>, mods: Vec<String>,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent("OffGridLauncher/1.3.0").build().map_err(e2s)
}
async fn get_json(c: &reqwest::Client, url: &str) -> Result<Value, String> {
    c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)
}
fn loader_name(deps: &Value) -> Result<String, String> {
    if deps["fabric-loader"].as_str().is_some() { Ok("Fabric".into()) }
    else if deps["neoforge"].as_str().is_some() { Ok("NeoForge".into()) }
    else if deps["forge"].as_str().is_some() { Ok("Forge".into()) }
    else { Err("У цій збірці немає підтримуваного завантажувача Fabric, Forge або NeoForge.".into()) }
}
fn safe_rel_path(raw: &str) -> Result<std::path::PathBuf, String> {
    let p = Path::new(raw);
    if raw.is_empty() || raw.contains('\\') || raw.contains(':') || p.is_absolute() ||
        p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("Збірка містить небезпечний шлях: {raw}"));
    }
    Ok(p.to_path_buf())
}
fn sha1_hex(bytes: &[u8]) -> String { format!("{:x}", Sha1::digest(bytes)) }

async fn fetch_project_versions(c: &reqwest::Client, project_id: &str) -> Result<Vec<ModpackVersionHit>, String> {
    let value: Value = get_json(c, &format!("{API}/project/{project_id}/version")).await?;
    let rows = value.as_array().ok_or("Modrinth повернув некоректний список версій.")?;
    let mut out = Vec::new();
    for v in rows {
        let version_id = match v["id"].as_str() { Some(x) => x, None => continue };
        let name = v["name"].as_str().or_else(|| v["version_number"].as_str()).unwrap_or("Release");
        let date = v["date_published"].as_str().unwrap_or("");
        let game_versions = match v["game_versions"].as_array() { Some(x) => x, None => continue };
        let loaders = match v["loaders"].as_array() { Some(x) => x, None => continue };
        for game in game_versions.iter().filter_map(Value::as_str) {
            for loader in loaders.iter().filter_map(Value::as_str) {
                let display_loader = match loader {
                    "fabric" => "Fabric",
                    "forge" => "Forge",
                    "neoforge" => "NeoForge",
                    _ => continue,
                };
                out.push(ModpackVersionHit {
                    version_id: version_id.to_string(),
                    name: name.to_string(),
                    minecraft_version: game.to_string(),
                    loader: display_loader.to_string(),
                    date_published: date.to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    Ok(out)
}

#[tauri::command]
pub async fn search_modpacks(
    query: String, game_version: String, loader: String, category: String, sort: String, offset: u32
) -> Result<Vec<ModpackHit>, String> {
    if query.trim().len() > 100 { return Err("Пошуковий запит задовгий.".into()); }
    let sort_key = match sort.as_str() { "downloads"=>"downloads", "follows"=>"follows", "newest"=>"newest", "updated"=>"updated", _=>"relevance" };
    let mut facets: Vec<Vec<String>> = vec![vec!["project_type:modpack".into()]];
    if !game_version.is_empty() { facets.push(vec![format!("versions:{game_version}")]); }
    if !loader.is_empty() { facets.push(vec![format!("categories:{loader}")]); }
    if !category.is_empty() { facets.push(vec![format!("categories:{category}")]); }
    let facets_json = serde_json::to_string(&facets).map_err(e2s)?;
    let c = client()?;
    let offset_text = offset.min(10000).to_string();
    let mut req = c.get(format!("{API}/search"))
        .query(&[("facets", facets_json.as_str()), ("index", sort_key), ("limit", "30"), ("offset", offset_text.as_str())]);
    if !query.trim().is_empty() { req = req.query(&[("query", query.trim())]); }
    let value: Value = req.send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.json().await.map_err(e2s)?;
    let hits = value["hits"].as_array().ok_or("Modrinth повернув некоректну відповідь")?;

    let base: Vec<ModpackHit> = hits.iter().filter_map(|h| Some(ModpackHit {
        project_id: h["project_id"].as_str()?.to_string(),
        slug: h["slug"].as_str()?.to_string(),
        title: h["title"].as_str()?.to_string(),
        description: h["description"].as_str().unwrap_or("").to_string(),
        icon_url: h["icon_url"].as_str().map(str::to_string),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        follows: h["follows"].as_u64().unwrap_or(0),
        author: h["author"].as_str().unwrap_or("").to_string(),
        date_published: h["date_created"].as_str().unwrap_or("").to_string(),
        date_modified: h["date_modified"].as_str().unwrap_or("").to_string(),
        latest_version: h["latest_version"].as_str().unwrap_or("").to_string(),
        versions: h["versions"].as_array().map(|a| a.iter().filter_map(|x|x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        categories: h["categories"].as_array().map(|a| a.iter().filter_map(|x|x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        available_versions: Vec::new(),
    })).collect();

    // Search facets are project-level tags. Verify the actual version-level game/loader
    // combinations so the UI never advertises an unsupported combination.
    let jobs = base.into_iter().map(|mut hit| {
        let client = c.clone();
        let selected_game_version = game_version.clone();
        let selected_loader = loader.clone();
        async move {
            let versions = fetch_project_versions(&client, &hit.project_id).await.unwrap_or_default();
            let filtered: Vec<ModpackVersionHit> = versions.into_iter().filter(|v| {
                (selected_game_version.is_empty() || v.minecraft_version == selected_game_version) &&
                (selected_loader.is_empty() || v.loader.eq_ignore_ascii_case(&selected_loader))
            }).collect();
            hit.available_versions = filtered;
            hit
        }
    });
    let mut result = futures::future::join_all(jobs).await;
    result.retain(|hit| !hit.available_versions.is_empty());
    Ok(result)
}

pub async fn get_details(project_id: &str, version_id: &str) -> Result<ModpackDetails, String> {
    let c = client()?;
    let version = get_json(&c, &format!("{API}/version/{version_id}")).await?;
    if version["project_id"].as_str() != Some(project_id) { return Err("Версія не належить цій збірці Modrinth.".into()); }
    let project = get_json(&c, &format!("{API}/project/{project_id}")).await?;
    let minecraft_version = version["game_versions"].as_array()
        .and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("").to_string();
    let loader = version["loaders"].as_array().and_then(|a| a.iter().filter_map(Value::as_str).find_map(|s| match s {
        "fabric" => Some("Fabric"), "forge" => Some("Forge"), "neoforge" => Some("NeoForge"), _ => None
    })).ok_or("У версії модпака немає підтримуваного завантажувача.")?.to_string();
    let gallery = project["gallery"].as_array().map(|items| items.iter().filter_map(|item| item["url"].as_str().map(str::to_string)).collect()).unwrap_or_default();
    let mut author = project["team"].as_str().unwrap_or("Автор Modrinth").to_string();
    if let Some(team_id) = project["team"].as_str() {
        if let Ok(team) = get_json(&c, &format!("{API}/team/{team_id}")).await {
            if let Some(name) = team.as_array().and_then(|a| a.first()).and_then(|m| m["user"]["username"].as_str()) { author = name.to_string(); }
        }
    }
    let mut mods: Vec<String> = Vec::new();
    if let Some(files) = version["files"].as_array() {
        if let Some(file) = files.iter().find(|f| f["filename"].as_str().unwrap_or("").to_ascii_lowercase().ends_with(".mrpack")) {
            if let Some(url) = file["url"].as_str().filter(|u| u.starts_with("https://")) {
                if let Ok(response) = c.get(url).send().await {
                  if let Ok(response) = response.error_for_status() {
                    if let Ok(bytes) = response.bytes().await {
                        if bytes.len() <= MAX_ARCHIVE {
                            if let Ok(mut archive) = ZipArchive::new(Cursor::new(bytes.as_ref())) {
                                if let Ok(mut index) = archive.by_name("modrinth.index.json") {
                                    let mut raw = String::new();
                                    if index.read_to_string(&mut raw).is_ok() {
                                        if let Ok(manifest) = serde_json::from_str::<Value>(&raw) {
                                            if let Some(entries) = manifest["files"].as_array() {
                                                for entry in entries {
                                                    if let Some(path) = entry["path"].as_str() {
                                                        let lower = path.to_ascii_lowercase();
                                                        if lower.starts_with("mods/") && lower.ends_with(".jar") {
                                                            let name = Path::new(path).file_name().and_then(|v| v.to_str()).unwrap_or(path).to_string();
                                                            mods.push(name);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                  }
                }
            }
        }
    }
    mods.sort(); mods.dedup();
    Ok(ModpackDetails {
        project_id: project_id.into(), version_id: version_id.into(),
        title: project["title"].as_str().unwrap_or("Modrinth Modpack").to_string(),
        version_name: version["name"].as_str().or_else(|| version["version_number"].as_str()).unwrap_or("Latest").to_string(),
        minecraft_version, loader, changelog: version["changelog"].as_str().unwrap_or("").to_string(),
        description: project["body"].as_str().unwrap_or("").to_string(), author,
        downloads: project["downloads"].as_u64().unwrap_or(0), follows: project["followers"].as_u64().unwrap_or(0),
        date_published: version["date_published"].as_str().unwrap_or("").to_string(),
        date_modified: project["updated"].as_str().unwrap_or("").to_string(),
        version_type: version["version_type"].as_str().unwrap_or("release").to_string(),
        gallery, mods,
    })
}

#[tauri::command]
pub async fn get_modpack_details(project_id: String, version_id: String) -> Result<ModpackDetails, String> {
    if project_id.len() > 64 || version_id.len() > 64 { return Err("Некоректне посилання на збірку.".into()); }
    get_details(&project_id, &version_id).await
}


#[tauri::command]
pub async fn list_modpack_versions(
    project_id: String, game_version: String, loader: String
) -> Result<Vec<ModpackVersionHit>, String> {
    if project_id.len() > 64 { return Err("Некоректний ID збірки.".into()); }
    let c = client()?;
    let versions = fetch_project_versions(&c, &project_id).await?;
    Ok(versions.into_iter().filter(|v| {
        (game_version.is_empty() || v.minecraft_version == game_version) &&
        (loader.is_empty() || v.loader.eq_ignore_ascii_case(&loader))
    }).collect())
}

#[tauri::command]
pub async fn install_modrinth_modpack(app: AppHandle, project_id: String, version_id: String) -> Result<Instance, String> {
    if project_id.len() > 64 || version_id.len() > 64 { return Err("Некоректний ID збірки Modrinth.".into()); }
    let details = get_details(&project_id, &version_id).await?;
    if details.minecraft_version.is_empty() { return Err("У версії збірки не вказана версія Minecraft.".into()); }
    let c = client()?;
    let version = get_json(&c, &format!("{API}/version/{version_id}")).await?;
    let file = version["files"].as_array().and_then(|a| a.iter().find(|f| f["primary"].as_bool()==Some(true)).or_else(||a.first()))
        .ok_or("Файл .mrpack не знайдено у версії Modrinth.")?;
    let filename = file["filename"].as_str().unwrap_or("");
    if !filename.to_ascii_lowercase().ends_with(".mrpack") { return Err("Modrinth повернув файл не у форматі .mrpack.".into()); }
    let url = file["url"].as_str().ok_or("У збірки немає посилання для завантаження.")?;
    if !url.starts_with("https://") { return Err("Modrinth повернув небезпечне посилання.".into()); }
    let bytes = c.get(url).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.bytes().await.map_err(e2s)?;
    if bytes.len() > MAX_ARCHIVE { return Err("Архів збірки перевищує ліміт 1 GB.".into()); }
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_ref())).map_err(|e|format!("Некоректний .mrpack: {e}"))?;
    if archive.len() > 30000 { return Err("У збірці забагато файлів.".into()); }
    let mut index_text = String::new();
    {
        let mut index = archive.by_name("modrinth.index.json").map_err(|_| "У .mrpack немає modrinth.index.json.")?;
        if index.size() > 4 * 1024 * 1024 { return Err("Маніфест збірки завеликий.".into()); }
        index.read_to_string(&mut index_text).map_err(e2s)?;
    }
    let index: Value = serde_json::from_str(&index_text).map_err(e2s)?;
    if index["formatVersion"].as_u64() != Some(1) || index["game"].as_str() != Some("minecraft") { return Err("Непідтримуваний формат Modrinth Modpack.".into()); }
    let deps = &index["dependencies"];
    let mc = deps["minecraft"].as_str().filter(|s| !s.is_empty()).ok_or("У збірці не вказана версія Minecraft.")?.to_string();
    let loader = loader_name(deps)?;
    let item = Instance { id:new_id(), name:details.title.chars().take(48).collect(), version:mc, loader, profile:String::new(), mods:0, installed:false };
    let dest = instance_dir(&app, &item)?;
    fs::create_dir_all(&dest).map_err(e2s)?;
    let result: Result<(), String> = async {
        let files = index["files"].as_array().ok_or("У маніфесті немає списку файлів.")?;
        let mut total = 0u64;
        for entry in files {
            if entry["env"]["client"].as_str() == Some("unsupported") { continue; }
            if entry["env"]["client"].as_str() == Some("optional") || entry["env"]["client"].as_str() == Some("required") || entry["env"]["client"].is_null() {
                if entry["env"]["client"].as_str() == Some("optional") { continue; }
            }
            if entry["downloads"].as_array().map(|a|a.is_empty()).unwrap_or(true) { continue; }
            let raw = entry["path"].as_str().ok_or("Файл у маніфесті не має шляху.")?;
            let rel = safe_rel_path(raw)?;
            let size = entry["fileSize"].as_u64().unwrap_or(0);
            if size > MAX_FILE as u64 { return Err(format!("Файл {raw} перевищує ліміт 512 MB.")); }
            total = total.saturating_add(size);
            if total > MAX_TOTAL { return Err("Загальний розмір файлів збірки перевищує 2 GB.".into()); }
            let download = entry["downloads"].as_array().and_then(|a|a.iter().find_map(|x|x.as_str())).ok_or("Немає URL файлу збірки.")?;
            if !download.starts_with("https://") { return Err("Збірка містить небезпечне посилання.".into()); }
            let data = c.get(download).send().await.map_err(e2s)?.error_for_status().map_err(e2s)?.bytes().await.map_err(e2s)?;
            if data.len() > MAX_FILE { return Err(format!("Завантажений файл {raw} перевищує ліміт 512 MB.")); }
            if let Some(expected) = entry["hashes"]["sha1"].as_str() {
                if !sha1_hex(&data).eq_ignore_ascii_case(expected) { return Err(format!("Перевірка SHA-1 не пройдена для {raw}.")); }
            }
            let target = dest.join(rel);
            if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(e2s)?; }
            fs::write(target, &data).map_err(e2s)?;
        }
        // Copy the pack's overrides and client-overrides into the instance.
        for prefix in ["overrides/", "client-overrides/"] {
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).map_err(e2s)?;
                let name = entry.name().to_string();
                if !name.starts_with(prefix) || entry.is_dir() { continue; }
                let rel_text = &name[prefix.len()..];
                let rel = safe_rel_path(rel_text)?;
                total = total.saturating_add(entry.size());
                if total > MAX_TOTAL { return Err("Розмір файлів збірки перевищує 2 GB.".into()); }
                let target = dest.join(rel);
                if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(e2s)?; }
                let mut out = fs::File::create(target).map_err(e2s)?;
                std::io::copy(&mut entry, &mut out).map_err(e2s)?;
            }
        }
        Ok(())
    }.await;
    if let Err(e) = result { let _ = fs::remove_dir_all(&dest); return Err(e); }
    for d in ["mods","config","resourcepacks","shaderpacks","saves"] { fs::create_dir_all(dest.join(d)).map_err(e2s)?; }
    add_instance(&app, &item)?;
    let mut decorated = item.clone();
    decorate(&app, &mut decorated)?;
    Ok(decorated)
}
