use crate::store;
use serde::Serialize;
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}};
use tauri::AppHandle;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[derive(Serialize)]
pub struct SnapshotInfo { pub id: String, pub created: String, pub size: u64, pub name: String }
fn folder(app: &AppHandle, id: &str) -> Result<PathBuf,String> {
    let item=store::find_instance(app,id)?;
    Ok(store::instance_dir(app,&item)?.join(".offgrid-snapshots"))
}
#[tauri::command]
pub fn list_snapshots(app: AppHandle, id: String) -> Result<Vec<SnapshotInfo>,String> {
    let dir=folder(&app,&id)?; if !dir.exists(){return Ok(vec![])}
    let mut out=vec![];
    for e in fs::read_dir(dir).map_err(store::e2s)? { let p=e.map_err(store::e2s)?.path(); if p.extension().and_then(|x|x.to_str())!=Some("zip"){continue}
      let m=fs::metadata(&p).map_err(store::e2s)?; let id=p.file_stem().unwrap_or_default().to_string_lossy().to_string();
      out.push(SnapshotInfo{id:id.clone(),created:id.clone(),size:m.len(),name:format!("Контрольна точка {id}")}); }
    out.sort_by(|a,b|b.id.cmp(&a.id)); Ok(out)
}
#[tauri::command]
pub fn create_snapshot(app: AppHandle, id: String, name: String) -> Result<SnapshotInfo,String> {
 let item=store::find_instance(&app,&id)?; let root=store::instance_dir(&app,&item)?; let dir=folder(&app,&id)?; fs::create_dir_all(&dir).map_err(store::e2s)?;
 let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(store::e2s)?.as_secs(); let file=format!("{stamp}.zip"); let path=dir.join(&file); let f=fs::File::create(&path).map_err(store::e2s)?; let mut zip=ZipWriter::new(f); let opts=SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
 // Saves are deliberately excluded: worlds are user progress and are managed separately.
 for top in ["mods","config","resourcepacks","shaderpacks"] { let base=root.join(top); if !base.exists(){continue} for entry in WalkDir::new(&base).follow_links(false) { let e=entry.map_err(store::e2s)?; let p=e.path(); let rel=p.strip_prefix(&root).map_err(store::e2s)?.to_string_lossy().replace('\\',"/"); if e.file_type().is_dir(){zip.add_directory(format!("{rel}/"),opts).map_err(store::e2s)?;} else {zip.start_file(rel,opts).map_err(store::e2s)?; let mut src=fs::File::open(p).map_err(store::e2s)?; std::io::copy(&mut src,&mut zip).map_err(store::e2s)?;} } }
 zip.start_file(".offgrid-snapshot.json",opts).map_err(store::e2s)?; let meta=serde_json::json!({"name":name,"created":stamp,"instance":id,"excludes":["saves"]}); zip.write_all(meta.to_string().as_bytes()).map_err(store::e2s)?; zip.finish().map_err(store::e2s)?;
 let size=fs::metadata(&path).map_err(store::e2s)?.len(); Ok(SnapshotInfo{id:stamp.to_string(),created:stamp.to_string(),size,name})
}
#[tauri::command]
pub fn delete_snapshot(app: AppHandle,id:String,snapshot_id:String)->Result<(),String>{ if !snapshot_id.chars().all(|c|c.is_ascii_digit()){return Err("Некоректна контрольна точка".into())} let p=folder(&app,&id)?.join(format!("{snapshot_id}.zip")); if !p.is_file(){return Err("Контрольну точку не знайдено".into())} fs::remove_file(p).map_err(store::e2s) }
#[tauri::command]
pub fn restore_snapshot(app: AppHandle,id:String,snapshot_id:String)->Result<String,String>{
 if !snapshot_id.chars().all(|c|c.is_ascii_digit()){return Err("Некоректна контрольна точка".into())}
 // Create a safety checkpoint of the current state before replacing anything.
 let _=create_snapshot(app.clone(),id.clone(),"Автоматична копія перед відновленням".into())?;
 let root={let item=store::find_instance(&app,&id)?;store::instance_dir(&app,&item)?}; let path=folder(&app,&id)?.join(format!("{snapshot_id}.zip")); let f=fs::File::open(path).map_err(store::e2s)?; let mut archive=ZipArchive::new(f).map_err(store::e2s)?;
 for top in ["mods","config","resourcepacks","shaderpacks"] { let target=root.join(top); if target.exists(){fs::remove_dir_all(&target).map_err(store::e2s)?;} fs::create_dir_all(&target).map_err(store::e2s)?; }
 for i in 0..archive.len(){let mut file=archive.by_index(i).map_err(store::e2s)?; let Some(enclosed)=file.enclosed_name().map(Path::to_path_buf) else {continue}; let first=enclosed.components().next().and_then(|c|c.as_os_str().to_str()).unwrap_or(""); if !["mods","config","resourcepacks","shaderpacks"].contains(&first){continue} let out=root.join(&enclosed); if file.is_dir(){fs::create_dir_all(&out).map_err(store::e2s)?;}else{if let Some(parent)=out.parent(){fs::create_dir_all(parent).map_err(store::e2s)?;} let mut dst=fs::File::create(out).map_err(store::e2s)?; let mut buf=Vec::new(); file.read_to_end(&mut buf).map_err(store::e2s)?; dst.write_all(&buf).map_err(store::e2s)?;} }
 Ok("Контрольну точку відновлено. Світи не змінювалися; перед відновленням створено резервну копію поточного стану.".into())
}
