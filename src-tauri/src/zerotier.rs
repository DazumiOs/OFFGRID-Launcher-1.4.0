use serde::Serialize;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Serialize, Clone)]
pub struct ZeroTierNetwork {
    pub id: String,
    pub name: String,
    pub status: String,
    pub assigned_addresses: Vec<String>,
}

#[derive(Serialize, Clone)]
pub struct ZeroTierPeer {
    pub id: String,
    pub role: String,
    pub latency: String,
    pub version: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct ZeroTierStatus {
    pub supported: bool,
    pub installed: bool,
    pub service_running: bool,
    pub cli_available: bool,
    pub node_id: String,
    pub version: String,
    pub networks: Vec<ZeroTierNetwork>,
    pub peers: Vec<ZeroTierPeer>,
    pub autostart_enabled: bool,
    pub message: String,
}

#[cfg(target_os = "windows")]
fn cli_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(program_files) = std::env::var_os("ProgramFiles(x86)") {
        let base = PathBuf::from(program_files);
        candidates.push(base.join("ZeroTier/One/zerotier-cli.bat"));
        candidates.push(base.join("ZeroTier/One/zerotier-cli.exe"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let base = PathBuf::from(program_files);
        candidates.push(base.join("ZeroTier/One/zerotier-cli.bat"));
        candidates.push(base.join("ZeroTier/One/zerotier-cli.exe"));
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(target_os = "windows")]
fn run_cli(args: &[&str]) -> Result<Output, String> {
    let path = cli_path().ok_or_else(|| "Не знайдено zerotier-cli. Перевір, чи встановлено ZeroTier One.".to_string())?;
    let output = if path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("bat")).unwrap_or(false) {
        let mut command = Command::new("cmd.exe");
        command.arg("/C").arg(&path).args(args).output()
    } else {
        Command::new(&path).args(args).output()
    }.map_err(|e| format!("Не вдалося виконати ZeroTier CLI: {e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() { String::from_utf8_lossy(&output.stdout).trim().to_string() } else { detail });
    }
    Ok(output)
}

#[cfg(target_os = "windows")]
fn service_running() -> bool {
    Command::new("sc.exe").args(["query", "ZeroTierOneService"]).output().map(|output| {
        String::from_utf8_lossy(&output.stdout).contains("RUNNING")
    }).unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn parse_networks(text: &str) -> Vec<ZeroTierNetwork> {
    text.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || fields[2].len() != 16 || !fields[2].chars().all(|c| c.is_ascii_hexdigit()) { return None; }
        let assigned = fields.get(8).map(|value| value.split(',').map(str::to_string).collect()).unwrap_or_default();
        Some(ZeroTierNetwork {
            id: fields[2].to_string(),
            name: fields.get(3).copied().unwrap_or("Без назви").to_string(),
            status: fields.get(5).copied().unwrap_or("unknown").to_string(),
            assigned_addresses: assigned,
        })
    }).collect()
}

#[cfg(target_os = "windows")]
fn autostart_enabled() -> bool {
    Command::new("sc.exe").args(["qc", "ZeroTierOneService"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("AUTO_START")).unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn parse_peers(text: &str) -> Vec<ZeroTierPeer> {
    text.lines().filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 || fields[0] != "200" || fields[1] != "listpeers" { return None; }
        Some(ZeroTierPeer { id: fields[2].to_string(), role: fields[3].to_string(), latency: fields[4].to_string(), version: fields[5].to_string(), path: fields.get(6).copied().unwrap_or("-").to_string() })
    }).collect()
}

#[tauri::command]
pub fn get_zerotier_status() -> ZeroTierStatus {
    #[cfg(target_os = "windows")]
    {
        let installed = cli_path().is_some();
        let running = service_running();
        let mut status = ZeroTierStatus {
            supported: true, installed, service_running: running, cli_available: installed && running,
            node_id: String::new(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: installed && autostart_enabled(),
            message: if !installed { "ZeroTier One не знайдено на цьому комп'ютері.".into() }
                else if !running { "ZeroTier встановлено, але системна служба не запущена.".into() }
                else { "ZeroTier працює.".into() },
        };
        if installed && running {
            if let Ok(output) = run_cli(&["status"]) {
                let text = String::from_utf8_lossy(&output.stdout);
                let fields: Vec<&str> = text.split_whitespace().collect();
                if fields.len() >= 4 { status.node_id = fields[2].to_string(); status.version = fields[3].to_string(); }
            }
            if let Ok(output) = run_cli(&["listnetworks"]) {
                status.networks = parse_networks(&String::from_utf8_lossy(&output.stdout));
            }
            if let Ok(output) = run_cli(&["listpeers"]) {
                status.peers = parse_peers(&String::from_utf8_lossy(&output.stdout));
            }
        }
        status
    }
    #[cfg(not(target_os = "windows"))]
    { ZeroTierStatus { supported: false, installed: false, service_running: false, cli_available: false, node_id: String::new(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: false, message: "Інтеграція ZeroTier наразі доступна лише у Windows-версії OffGrid.".into() } }
}

#[tauri::command]
pub fn join_zerotier_network(network_id: String) -> Result<String, String> {
    let id = network_id.trim();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Network ID має містити рівно 16 шістнадцяткових символів.".into());
    }
    #[cfg(target_os = "windows")]
    {
        if !service_running() { return Err("Служба ZeroTier не запущена. Спочатку натисни «Запустити ZeroTier».".into()); }
        run_cli(&["join", id])?;
        Ok("Запит на підключення надіслано. Якщо мережа приватна, її власник має авторизувати цей пристрій у ZeroTier Central.".into())
    }
    #[cfg(not(target_os = "windows"))]
    { let _ = id; Err("Інтеграція доступна лише у Windows.".into()) }
}

#[tauri::command]
pub fn leave_zerotier_network(network_id: String) -> Result<String, String> {
    let id = network_id.trim();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Некоректний Network ID.".into()); }
    #[cfg(target_os = "windows")]
    { run_cli(&["leave", id])?; Ok("Пристрій від'єднано від мережі.".into()) }
    #[cfg(not(target_os = "windows"))]
    { let _ = id; Err("Інтеграція доступна лише у Windows.".into()) }
}

#[tauri::command]
pub fn start_zerotier_service() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        if cli_path().is_none() { return Err("Спочатку встанови ZeroTier One з офіційного сайту.".into()); }
        if service_running() { return Ok("Служба ZeroTier уже запущена.".into()); }
        let script = "Start-Process -FilePath 'sc.exe' -ArgumentList @('start','ZeroTierOneService') -Verb RunAs -Wait";
        Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).spawn()
            .map_err(|e| format!("Не вдалося запросити запуск служби ZeroTier: {e}"))?;
        Ok("Надано запит на запуск служби. Підтверди запит UAC Windows, зачекай кілька секунд і онови статус.".into())
    }
    #[cfg(not(target_os = "windows"))]
    { Err("Інтеграція доступна лише у Windows.".into()) }
}

#[tauri::command]
pub fn open_zerotier_app() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let candidates = [
            std::env::var_os("ProgramFiles(x86)").map(PathBuf::from).map(|p| p.join("ZeroTier/One/ZeroTier One.exe")),
            std::env::var_os("ProgramFiles").map(PathBuf::from).map(|p| p.join("ZeroTier/One/ZeroTier One.exe")),
        ];
        let app = candidates.into_iter().flatten().find(|p| p.is_file()).ok_or("Не знайдено інтерфейс ZeroTier One.")?;
        Command::new(app).spawn().map_err(|e| format!("Не вдалося відкрити ZeroTier: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    { Err("Інтеграція доступна лише у Windows.".into()) }
}


#[tauri::command]
pub fn set_zerotier_autostart(enabled: bool) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        if cli_path().is_none() { return Err("ZeroTier One не встановлено.".into()); }
        let start_type = if enabled { "auto" } else { "demand" };
        let script = format!("Start-Process -FilePath 'sc.exe' -ArgumentList @('config','ZeroTierOneService','start=','{}') -Verb RunAs -Wait", start_type);
        Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script]).spawn().map_err(|e| format!("Не вдалося запросити зміну автозапуску: {e}"))?;
        Ok(if enabled { "Запит на ввімкнення автозапуску надіслано. Підтверди UAC Windows.".into() } else { "Запит на вимкнення автозапуску надіслано. Підтверди UAC Windows.".into() })
    }
    #[cfg(not(target_os = "windows"))]
    { let _ = enabled; Err("Інтеграція доступна лише у Windows.".into()) }
}

#[tauri::command]
pub fn test_zerotier_peer(address: String, port: u16) -> Result<String, String> {
    let host = address.trim().split('/').next().unwrap_or("");
    let socket: SocketAddr = format!("{}:{}", host, port).parse().map_err(|_| "Вкажи коректну IPv4/IPv6 адресу та порт.".to_string())?;
    match TcpStream::connect_timeout(&socket, Duration::from_secs(3)) {
        Ok(_) => Ok(format!("TCP-з'єднання з {} успішне.", socket)),
        Err(error) => Err(format!("Не вдалося встановити TCP-з'єднання з {}: {}. Перевір IP, порт, Firewall та чи відкритий LAN-світ.", socket, error)),
    }
}
