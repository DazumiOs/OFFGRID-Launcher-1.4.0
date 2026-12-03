//! Sharing builds: export to a ZIP and import from a ZIP.
use crate::store::{
    add_instance, decorate, e2s, instance_dir, instances_dir, new_id, valid_component, Instance,
};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path},
};
use tauri::AppHandle;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const BASE_DIRS: [&str; 4] = ["mods", "config", "resourcepacks", "shaderpacks"];

pub fn export(
    app: &AppHandle,
    item: &Instance,
    destination: &str,
    include_saves: bool,
) -> Result<String, String> {
    let folder = instance_dir(app, item)?;
    if !folder.is_dir() {
        return Err("Папку збірки не знайдено".into());
    }
    let mut skip: Vec<&str> = vec!["logs", "crash-reports", "screenshots", ".fabric", ".mixin.out"];
    if !include_saves {
        skip.push("saves");
    }
    let file = File::create(destination).map_err(e2s)?;
    let mut zip = ZipWriter::new(file);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    let manifest = json!({
        "format": "offgrid-pack",
        "formatVersion": 1,
        "name": item.name,
        "minecraftVersion": item.version,
        "loader": item.loader,
        "mods": item.mods,
        "includesSaves": include_saves,
        "createdWith": "OffGrid Launcher 0.9.0"
    });
    zip.start_file("offgrid-manifest.json", deflated).map_err(e2s)?;
    zip.write_all(manifest.to_string().as_bytes()).map_err(e2s)?;

    let mut count = 0usize;
    let mut total = 0u64;
    let walker = WalkDir::new(&folder)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let rel = match e.path().strip_prefix(&folder) {
                Ok(r) => r,
                Err(_) => return true,
            };
            match rel.components().next() {
                Some(Component::Normal(n)) => {
                    let n = n.to_string_lossy();
                    !skip.iter().any(|s| *s == &*n)
                }
                _ => true,
            }
        });
    for entry in walker.filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
        let fname = entry.file_name().to_string_lossy().to_lowercase();
        if fname == "launcher.log" || fname == "usercache.json" {
            continue;
        }
        let rel = entry.path().strip_prefix(&folder).map_err(e2s)?;
        let name = format!("files/{}", rel.to_string_lossy().replace('\\', "/"));
        total += entry.metadata().map_err(e2s)?.len();
        if total > LIMIT {
            return Err("Збірка завелика для експорту (ліміт 2 GB). Спробуй без світів.".into());
        }
        let already_compressed = matches!(
            entry
                .path()
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .as_deref(),
            Some("jar") | Some("zip") | Some("png") | Some("jpg") | Some("ogg")
        );
        zip.start_file(name, if already_compressed { stored } else { deflated })
            .map_err(e2s)?;
        let mut f = File::open(entry.path()).map_err(e2s)?;
        std::io::copy(&mut f, &mut zip).map_err(e2s)?;
        count += 1;
    }
    zip.finish().map_err(e2s)?;
    Ok(format!(
        "Архів створено ({} файлів, {:.0} MB). Надішли його другу.",
        count,
        total as f64 / 1_048_576.0
    ))
}

fn extract_all(archive: &mut ZipArchive<File>, dest: &Path) -> Result<(), String> {
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(e2s)?;
        let name = entry.name().to_string();
        if !name.starts_with("files/") || name.len() <= 6 {
            continue;
        }
        let rel = Path::new(&name[6..]);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("Архів містить небезпечний шлях.".into());
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(e2s)?;
            continue;
        }
        total += entry.size();
        if total > LIMIT {
            return Err("Розмір архіву перевищує 2 GB.".into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(e2s)?;
        }
        let mut f = File::create(&out).map_err(e2s)?;
        std::io::copy(&mut entry, &mut f).map_err(e2s)?;
    }
    Ok(())
}

pub fn import(app: &AppHandle, source: &str) -> Result<Instance, String> {
    let f = File::open(source).map_err(e2s)?;
    let mut archive = ZipArchive::new(f).map_err(|e| format!("Некоректний ZIP: {e}"))?;
    if archive.len() > 20000 {
        return Err("В архіві забагато файлів.".into());
    }
    let mut text = String::new();
    {
        let m = archive
            .by_name("offgrid-manifest.json")
            .map_err(|_| "Це не збірка OffGrid: у архіві немає offgrid-manifest.json.")?;
        m.take(65536).read_to_string(&mut text).map_err(e2s)?;
    }
    let manifest: Value = serde_json::from_str(&text).map_err(e2s)?;
    if manifest["format"] != "offgrid-pack" || manifest["formatVersion"] != 1 {
        return Err("Непідтримуваний формат збірки.".into());
    }
    let loader = manifest["loader"].as_str().unwrap_or("Vanilla");
    if !["Vanilla", "Fabric", "Forge", "NeoForge"].contains(&loader) {
        return Err(format!(
            "Ця збірка потребує {loader}, який лаунчер поки не підтримує."
        ));
    }
    let version = manifest["minecraftVersion"].as_str().unwrap_or("");
    if !valid_component(version) {
        return Err("У збірці вказана некоректна версія Minecraft.".into());
    }
    let name: String = manifest["name"]
        .as_str()
        .unwrap_or("Imported Pack")
        .chars()
        .take(48)
        .collect();

    let mut item = Instance {
        id: new_id(),
        name,
        version: version.to_string(),
        loader: loader.to_string(),
        profile: String::new(),
        mods: 0,
        installed: false,
    };
    let dest = instances_dir(app)?.join(&item.id);
    fs::create_dir_all(&dest).map_err(e2s)?;
    if let Err(e) = extract_all(&mut archive, &dest) {
        let _ = fs::remove_dir_all(&dest);
        return Err(e);
    }
    for d in BASE_DIRS {
        fs::create_dir_all(dest.join(d)).map_err(e2s)?;
    }
    add_instance(app, &item)?;
    decorate(app, &mut item)?;
    Ok(item)
}


#[derive(serde::Serialize, serde::Deserialize)]
struct LinkMod {
    filename: String,
    sha1: String,
    modrinth_version: Option<String>,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct LinkManifest {
    format: String,
    format_version: u32,
    name: String,
    minecraft_version: String,
    loader: String,
    mods: Vec<LinkMod>,
}
fn hex_sha1(path: &Path) -> Result<String, String> {
    use sha1::{Digest, Sha1};
    let bytes = fs::read(path).map_err(e2s)?;
    Ok(format!("{:x}", Sha1::digest(bytes)))
}
fn b64(data: &[u8]) -> String {
    const T: &[u8;64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out=String::new();
    for c in data.chunks(3) {
        let a=c[0] as u32; let b=if c.len()>1 {c[1] as u32} else {0}; let d=if c.len()>2 {c[2] as u32} else {0};
        let n=(a<<16)|(b<<8)|d;
        out.push(T[((n>>18)&63) as usize] as char);
        out.push(T[((n>>12)&63) as usize] as char);
        out.push(if c.len()>1 {T[((n>>6)&63) as usize] as char} else {'='});
        out.push(if c.len()>2 {T[(n&63) as usize] as char} else {'='});
    }
    out
}
pub async fn build_share_manifest(app: &AppHandle, id: &str) -> Result<String,String> {
    let item=crate::store::find_instance(app,id)?;
    let mods_dir=instance_dir(app,&item)?.join("mods");
    let mut mods=Vec::new();
    if mods_dir.is_dir() {
        for ent in fs::read_dir(&mods_dir).map_err(e2s)? {
            let path=ent.map_err(e2s)?.path();
            if !path.is_file() || path.extension().map(|x|x!="jar").unwrap_or(true) { continue; }
            let hash=hex_sha1(&path)?;
            let lookup=reqwest::Client::new().get(format!("https://api.modrinth.com/v2/version_file/{hash}?algorithm=sha1")).send().await;
            let version_id=if let Ok(resp)=lookup { if resp.status().is_success() { resp.json::<Value>().await.ok().and_then(|v|v["id"].as_str().map(str::to_string)) } else {None} } else {None};
            mods.push(LinkMod { filename:path.file_name().unwrap_or_default().to_string_lossy().to_string(), sha1:hash, modrinth_version:version_id });
        }
    }
    let manifest=LinkManifest { format:"offgrid-link".into(), format_version:1, name:item.name, minecraft_version:item.version, loader:item.loader, mods };
    serde_json::to_string(&manifest).map_err(e2s)
}
fn hex_sha1_bytes(data:&[u8])->String {
    use sha1::{Digest,Sha1}; format!("{:x}",Sha1::digest(data))
}
pub async fn import_share_manifest(app:&AppHandle, manifest_json:&str)->Result<String,String> {
    let manifest:LinkManifest=serde_json::from_str(manifest_json).map_err(e2s)?;
    if manifest.format!="offgrid-link" || manifest.format_version!=1 { return Err("Непідтримуваний формат посилання.".into()); }
    if !valid_component(&manifest.minecraft_version) || !["Vanilla","Fabric","Forge","NeoForge"].contains(&manifest.loader.as_str()) { return Err("Маніфест містить некоректну версію або завантажувач.".into()); }
    let mut item=Instance{id:new_id(),name:manifest.name.chars().take(48).collect(),version:manifest.minecraft_version,loader:manifest.loader,profile:String::new(),mods:0,installed:false};
    let dir=instances_dir(app)?.join(&item.id); fs::create_dir_all(dir.join("mods")).map_err(e2s)?;
    add_instance(app,&item)?;
    let client=reqwest::Client::new(); let mut downloaded=0usize; let mut missing=Vec::new();
    for m in manifest.mods.iter().take(300) {
        let Some(version_id)=&m.modrinth_version else { missing.push(m.filename.clone()); continue; };
        let v:Value=match client.get(format!("https://api.modrinth.com/v2/version/{version_id}")).send().await.and_then(|r|r.error_for_status()).map_err(|e|e.to_string()) {
            Ok(r)=>match r.json().await {Ok(v)=>v,Err(_)=>{missing.push(m.filename.clone());continue}},
            Err(_)=>{missing.push(m.filename.clone());continue}
        };
        let files=v["files"].as_array().cloned().unwrap_or_default();
        let file=files.iter().find(|f|f["primary"]==true).or_else(||files.first());
        if let Some(f)=file {
            if let (Some(filename),Some(download))=(f["filename"].as_str(),f["url"].as_str()) {
                let safe_name=Path::new(filename).file_name().and_then(|n|n.to_str()).ok_or("Modrinth повернув некоректну назву файлу")?;
                if safe_name != filename || !safe_name.to_ascii_lowercase().ends_with(".jar") { missing.push(m.filename.clone()); continue; }
                let response = match client.get(download).send().await {
                    Ok(response) => match response.error_for_status() { Ok(response) => response, Err(_) => { missing.push(m.filename.clone()); continue; } },
                    Err(_) => { missing.push(m.filename.clone()); continue; }
                };
                let bytes = match response.bytes().await { Ok(bytes) => bytes, Err(_) => { missing.push(m.filename.clone()); continue; } };
                let actual=hex_sha1_bytes(&bytes);
                if actual != m.sha1 { missing.push(m.filename.clone()); continue; }
                let target=dir.join("mods").join(safe_name);
                if fs::write(target,bytes).is_err() { missing.push(m.filename.clone()); continue; }
                downloaded+=1;
            } else {missing.push(m.filename.clone());}
        } else {missing.push(m.filename.clone());}
    }
    decorate(app,&mut item)?;
    let result = serde_json::json!({
        "instance_id": item.id,
        "instance_name": item.name,
        "downloaded": downloaded,
        "missing": missing
    });
    serde_json::to_string(&result).map_err(e2s)
}
