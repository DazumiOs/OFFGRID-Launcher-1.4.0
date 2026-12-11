use serde::Serialize;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW: жодних консольних вікон
    command
}

#[cfg(not(target_os = "windows"))]
fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command { Command::new(program) }

#[derive(Serialize, Clone)]
pub struct ZeroTierNetwork { pub id: String, pub name: String, pub status: String, pub assigned_addresses: Vec<String> }
#[derive(Serialize, Clone)]
pub struct ZeroTierPeer { pub id: String, pub role: String, pub latency: String, pub version: String, pub path: String }
#[derive(Serialize)]
pub struct ZeroTierStatus {
    pub supported: bool, pub installed: bool, pub service_running: bool, pub cli_available: bool,
    pub node_id: String, pub version: String, pub networks: Vec<ZeroTierNetwork>, pub peers: Vec<ZeroTierPeer>,
    pub autostart_enabled: bool, pub message: String,
}

#[cfg(target_os = "windows")]
fn cli_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for root in [std::env::var_os("ProgramFiles(x86)"), std::env::var_os("ProgramFiles")].into_iter().flatten() {
        let base = PathBuf::from(root).join("ZeroTier/One");
        candidates.push(base.join("zerotier-cli.bat"));
        candidates.push(base.join("zerotier-cli.exe"));
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(target_os = "windows")]
fn run_cli(args: &[&str]) -> Result<Output, String> {
    let path = cli_path().ok_or_else(|| "Не знайдено zerotier-cli. Перевір, чи встановлено ZeroTier One.".to_string())?;
    let result = if path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("bat")).unwrap_or(false) {
        hidden_command("cmd.exe").arg("/C").arg(&path).args(args).output()
    } else { hidden_command(&path).args(args).output() };
    let output = result.map_err(|e| format!("Не вдалося виконати ZeroTier CLI: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        return Err(if detail.is_empty() { format!("ZeroTier CLI завершився з кодом {}.", output.status) } else { detail });
    }
    Ok(output)
}

#[cfg(target_os = "windows")]
fn service_running() -> bool {
    hidden_command("sc.exe").args(["query", "ZeroTierOneService"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("RUNNING")).unwrap_or(false)
}
#[cfg(target_os = "windows")]
fn autostart_enabled() -> bool {
    hidden_command("sc.exe").args(["qc", "ZeroTierOneService"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("AUTO_START")).unwrap_or(false)
}
#[cfg(target_os = "windows")]
fn parse_networks(text: &str) -> Vec<ZeroTierNetwork> {
    text.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || fields[2].len() != 16 || !fields[2].chars().all(|c| c.is_ascii_hexdigit()) { return None; }
        Some(ZeroTierNetwork { id: fields[2].to_string(), name: fields.get(3).copied().unwrap_or("Без назви").to_string(), status: fields.get(5).copied().unwrap_or("unknown").to_string(), assigned_addresses: fields.get(8).map(|v| v.split(',').map(str::to_string).collect()).unwrap_or_default() })
    }).collect()
}
#[cfg(target_os = "windows")]
fn parse_peers(text: &str) -> Vec<ZeroTierPeer> {
    text.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || fields[0] != "200" || fields[1] != "listpeers" { return None; }
        Some(ZeroTierPeer { id: fields[2].to_string(), role: fields[3].to_string(), latency: fields[4].to_string(), version: fields[5].to_string(), path: fields.get(6).copied().unwrap_or("-").to_string() })
    }).collect()
}

fn status_sync() -> ZeroTierStatus {
    #[cfg(target_os = "windows")]
    {
        let installed = cli_path().is_some();
        let running = service_running();
        let mut status = ZeroTierStatus { supported: true, installed, service_running: running, cli_available: installed && running, node_id: String::new(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: installed && autostart_enabled(), message: if !installed { "ZeroTier One не знайдено на цьому комп'ютері.".into() } else if !running { "ZeroTier встановлено, але системна служба не запущена.".into() } else { "ZeroTier працює.".into() } };
        if installed && running {
            match run_cli(&["status"]) {
                Ok(o) => { let raw = String::from_utf8_lossy(&o.stdout); let fields: Vec<&str> = raw.split_whitespace().collect(); if fields.len() >= 4 { status.node_id = fields[2].to_string(); status.version = fields[3].to_string(); } },
                Err(error) => { status.cli_available = false; status.message = format!("Служба ZeroTier запущена, але CLI не має доступу до керування: {}. Якщо повідомляється про authtoken.secret, закрий OffGrid і запусти його один раз від імені адміністратора або перевір права служби ZeroTier.", error); return status; },
            }
            match run_cli(&["listnetworks"]) { Ok(o) => status.networks = parse_networks(&String::from_utf8_lossy(&o.stdout)), Err(e) => { status.cli_available = false; status.message = format!("Не вдалося отримати список мереж ZeroTier: {}", e); return status; } }
            match run_cli(&["listpeers"]) { Ok(o) => status.peers = parse_peers(&String::from_utf8_lossy(&o.stdout)), Err(e) => { status.cli_available = false; status.message = format!("Не вдалося отримати список вузлів ZeroTier: {}", e); } }
        }
        status
    }
    #[cfg(not(target_os = "windows"))]
    { ZeroTierStatus { supported: false, installed: false, service_running: false, cli_available: false, node_id: String::new(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: false, message: "Інтеграція ZeroTier наразі доступна лише у Windows-версії OffGrid.".into() } }
}

#[tauri::command]
pub async fn get_zerotier_status() -> ZeroTierStatus {
    tauri::async_runtime::spawn_blocking(status_sync).await.unwrap_or_else(|_| ZeroTierStatus { supported: cfg!(target_os = "windows"), installed: false, service_running: false, cli_available: false, node_id: String::new(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: false, message: "Не вдалося перевірити ZeroTier у фоновому режимі.".into() })
}

fn join_sync(network_id: String) -> Result<String, String> {
    let id = network_id.trim().to_string();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Network ID має містити рівно 16 шістнадцяткових символів.".into()); }
    #[cfg(target_os = "windows")]
    { if !service_running() { return Err("Служба ZeroTier не запущена. Запусти її кнопкою або вручну через Служби Windows.".into()); } run_cli(&["join", &id])?; Ok("Запит на підключення надіслано. Статус оновиться автоматично. Якщо мережа приватна, власник має авторизувати цей пристрій.".into()) }
    #[cfg(not(target_os = "windows"))]
    { let _ = id; Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn join_zerotier_network(network_id: String) -> Result<String, String> { tauri::async_runtime::spawn_blocking(move || join_sync(network_id)).await.map_err(|e| format!("Помилка фонового підключення: {e}"))? }

fn leave_sync(network_id: String) -> Result<String, String> {
    let id = network_id.trim().to_string();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Некоректний Network ID.".into()); }
    #[cfg(target_os = "windows")]
    { run_cli(&["leave", &id])?; Ok("Пристрій від'єднано від мережі.".into()) }
    #[cfg(not(target_os = "windows"))]
    { let _ = id; Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn leave_zerotier_network(network_id: String) -> Result<String, String> { tauri::async_runtime::spawn_blocking(move || leave_sync(network_id)).await.map_err(|e| format!("Помилка фонового відключення: {e}"))? }

fn start_service_sync() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    { if cli_path().is_none() { return Err("ZeroTier One не встановлено. Встанови його з офіційного сайту.".into()); } if service_running() { return Ok("Служба ZeroTier уже запущена.".into()); }
      let script = "Start-Process -FilePath 'sc.exe' -ArgumentList @('start','ZeroTierOneService') -Verb RunAs -Wait";
      hidden_command("powershell.exe").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script]).spawn().map_err(|e| format!("Не вдалося відкрити запит UAC: {e}. Запусти ZeroTier вручну через Служби Windows."))?;
      Ok("Запит на запуск служби надіслано. Підтверди UAC; OffGrid перевірить стан автоматично. Якщо служба не запуститься, скористайся інструкцією ручного запуску.".into()) }
    #[cfg(not(target_os = "windows"))]
    { Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn start_zerotier_service() -> Result<String, String> { tauri::async_runtime::spawn_blocking(start_service_sync).await.map_err(|e| format!("Помилка запуску ZeroTier: {e}"))? }

fn open_app_sync() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    { let mut candidates = Vec::new(); for root in [std::env::var_os("ProgramFiles(x86)"), std::env::var_os("ProgramFiles")].into_iter().flatten() { let base = PathBuf::from(root).join("ZeroTier/One"); candidates.push(base.join("ZeroTier One.exe")); candidates.push(base.join("zerotier_desktop_ui.exe")); }
      let app = candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| "Графічний застосунок ZeroTier не знайдено. Відкрий його вручну через меню Пуск або перевстанови ZeroTier One.".to_string())?;
      // Якщо tray-клієнт уже запущений, не створюємо ще один екземпляр.
      let already_running = hidden_command("tasklist.exe").args(["/FI", "IMAGENAME eq ZeroTier One.exe", "/NH"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("ZeroTier One.exe")) .unwrap_or(false);
      if already_running { return Ok(()); }
      hidden_command(app).spawn().map_err(|e| format!("Не вдалося відкрити ZeroTier: {e}"))?; Ok(()) }
    #[cfg(not(target_os = "windows"))]
    { Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn open_zerotier_app() -> Result<(), String> { tauri::async_runtime::spawn_blocking(open_app_sync).await.map_err(|e| format!("Помилка відкриття ZeroTier: {e}"))? }

#[tauri::command]
pub fn open_zerotier_services() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    { hidden_command("mmc.exe").arg("services.msc").spawn().map_err(|e| format!("Не вдалося відкрити Служби Windows: {e}"))?; Ok(()) }
    #[cfg(not(target_os = "windows"))]
    { Err("Інтеграція доступна лише у Windows.".into()) }
}

fn autostart_sync(enabled: bool) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    { if cli_path().is_none() { return Err("ZeroTier One не встановлено.".into()); } let mode = if enabled { "auto" } else { "demand" }; let script = format!("Start-Process -FilePath 'sc.exe' -ArgumentList @('config','ZeroTierOneService','start=','{}') -Verb RunAs -Wait", mode); hidden_command("powershell.exe").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]).spawn().map_err(|e| format!("Не вдалося запросити зміну автозапуску: {e}"))?; Ok("Запит на зміну автозапуску надіслано. Підтверди UAC Windows.".into()) }
    #[cfg(not(target_os = "windows"))]
    { let _ = enabled; Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn set_zerotier_autostart(enabled: bool) -> Result<String, String> { tauri::async_runtime::spawn_blocking(move || autostart_sync(enabled)).await.map_err(|e| format!("Помилка автозапуску: {e}"))? }

fn test_peer_sync(address: String, port: u16) -> Result<String, String> {
    let host = address.trim().split('/').next().unwrap_or("");
    let socket: SocketAddr = format!("{}:{}", host, port).parse().map_err(|_| "Вкажи коректну IPv4-адресу та порт.".to_string())?;
    match TcpStream::connect_timeout(&socket, Duration::from_secs(3)) { Ok(_) => Ok(format!("TCP-з'єднання з {} успішне.", socket)), Err(error) => Err(format!("Не вдалося встановити TCP-з'єднання з {}: {}. Перевір IP, порт, Firewall та чи відкритий LAN-світ.", socket, error)) }
}
#[tauri::command]
pub async fn test_zerotier_peer(address: String, port: u16) -> Result<String, String> { tauri::async_runtime::spawn_blocking(move || test_peer_sync(address, port)).await.map_err(|e| format!("Помилка перевірки з'єднання: {e}"))? }
