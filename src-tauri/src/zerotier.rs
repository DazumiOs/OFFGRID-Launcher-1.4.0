use serde::Serialize;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;
use std::sync::{Mutex, OnceLock};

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
#[derive(Serialize, Clone)]
pub struct ZeroTierStatus {
    pub supported: bool, pub installed: bool, pub service_running: bool, pub cli_available: bool,
    pub node_id: String, pub device_name: String, pub version: String, pub networks: Vec<ZeroTierNetwork>, pub peers: Vec<ZeroTierPeer>,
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
fn device_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Цей пристрій".to_string())
}

#[cfg(target_os = "windows")]
fn local_node_id() -> String {
    let Some(program_data) = std::env::var_os("ProgramData") else { return String::new(); };
    let path = PathBuf::from(program_data).join("ZeroTier/One/identity.public");
    let Ok(contents) = std::fs::read_to_string(path) else { return String::new(); };
    let candidate = contents.trim().split(':').next().unwrap_or("").trim();
    if candidate.len() == 10 && candidate.chars().all(|c| c.is_ascii_hexdigit()) {
        candidate.to_string()
    } else {
        String::new()
    }
}

#[cfg(not(target_os = "windows"))]
fn local_node_id() -> String { String::new() }

#[cfg(target_os = "windows")]
fn is_managed_address(value: &str) -> bool {
    let candidate = value.trim().trim_end_matches(',').trim();
    let address = candidate.split('/').next().unwrap_or("");
    address.parse::<std::net::IpAddr>().is_ok()
}

#[cfg(target_os = "windows")]
fn parse_networks(text: &str) -> Vec<ZeroTierNetwork> {
    // Normalize BOM/whitespace and locate the Network ID instead of relying
    // on a fixed column offset across ZeroTier CLI releases.
    text.lines().filter_map(|line| {
        let clean = line.trim().trim_start_matches('\u{feff}');
        let fields: Vec<&str> = clean.split_whitespace().collect();
        if fields.len() < 6 || fields.get(0).copied() != Some("200")
            || fields.get(1).copied() != Some("listnetworks") {
            return None;
        }
        let id_index = fields.iter().position(|field| field.len() == 16 && field.chars().all(|c| c.is_ascii_hexdigit()))?;
        if id_index + 3 >= fields.len() { return None; }

        // Standard output: 200 listnetworks <id> <name> <mac> <status> <type> <dev> <addresses>
        let id = fields[id_index].to_string();
        let name = fields.get(id_index + 1).copied().filter(|v| *v != "-").unwrap_or("Без назви").to_string();
        let status = fields.get(id_index + 3).copied().unwrap_or("unknown").to_string();
        let mut assigned_addresses: Vec<String> = fields.iter()
            .skip(id_index + 6)
            .flat_map(|field| field.split(','))
            .map(|value| value.trim().trim_end_matches(','))
            .filter(|value| is_managed_address(value))
            .map(str::to_string)
            .collect();
        if assigned_addresses.is_empty() {
            assigned_addresses = fields.iter().skip(id_index + 5)
                .flat_map(|field| field.split(','))
                .map(|value| value.trim().trim_end_matches(','))
                .filter(|value| is_managed_address(value))
                .map(str::to_string).collect();
        }
        assigned_addresses.sort();
        assigned_addresses.dedup();
        Some(ZeroTierNetwork { id, name, status, assigned_addresses })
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

#[cfg(target_os = "windows")]
static STATUS_CACHE: OnceLock<Mutex<Option<ZeroTierStatus>>> = OnceLock::new();

#[cfg(target_os = "windows")]
fn cache_status(status: &ZeroTierStatus) {
    if let Ok(mut cache) = STATUS_CACHE.get_or_init(|| Mutex::new(None)).lock() {
        *cache = Some(status.clone());
    }
}

#[cfg(target_os = "windows")]
fn cached_status() -> Option<ZeroTierStatus> {
    STATUS_CACHE.get().and_then(|cache| cache.lock().ok().and_then(|value| value.clone()))
}

#[cfg(target_os = "windows")]
fn run_cli_sequence_elevated(commands: &[Vec<String>]) -> Result<Vec<String>, String> {
    let path = cli_path().ok_or_else(|| "Не знайдено zerotier-cli. Перевір, чи встановлено ZeroTier One.".to_string())?;
    if !path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("bat")).unwrap_or(false) {
        return Err("Не знайдено zerotier-cli.bat для безпечного запуску з UAC.".into());
    }

    // Execute the CLI in a genuinely elevated PowerShell process and write
    // UTF-8 output files. This avoids nested cmd/PowerShell encoding/quoting
    // issues that could make joined networks appear absent.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let prefix = format!("offgrid-zt-{}-{stamp}", std::process::id());
    let script_path = std::env::temp_dir().join(format!("{prefix}.ps1"));
    let ps_quote = |value: &str| -> String { value.replace('\'', "''") };
    let cli = ps_quote(&path.to_string_lossy());
    let mut outputs = Vec::new();
    let mut script = String::from("$ErrorActionPreference = 'Stop'\r\n");
    script.push_str(&format!("$cli = '{cli}'\r\n"));
    script.push_str("# Keep CLI error text for the caller; a non-zero CLI exit must not hide diagnostics.\r\n");

    for (index, args) in commands.iter().enumerate() {
        if args.iter().any(|arg| arg.contains('"') || arg.contains('\'') || arg.contains('\r') || arg.contains('\n') || arg.contains('&') || arg.contains('|') || arg.contains('>') || arg.contains('<') || arg.contains(';')) {
            return Err("Некоректний аргумент команди ZeroTier.".into());
        }
        let out = std::env::temp_dir().join(format!("{prefix}-{index}.out"));
        outputs.push(out.clone());
        let out_ps = ps_quote(&out.to_string_lossy());
        let args_ps = args.iter().map(|arg| format!("'{}'", ps_quote(arg))).collect::<Vec<_>>().join(", ");
        script.push_str(&format!(
            "$result = @(& $cli {args_ps} 2>&1); $exitCode = $LASTEXITCODE; $text = ($result | Out-String); [System.IO.File]::WriteAllText('{out_ps}', ($text + \"`n__OFFGRID_EXITCODE=\" + $exitCode), (New-Object System.Text.UTF8Encoding($false)))\r\n"
        ));
    }
    script.push_str("exit 0\r\n");
    std::fs::write(&script_path, script)
        .map_err(|e| format!("Не вдалося підготувати запит UAC: {e}"))?;

    let script_arg = format!(
        r#"$childArgs = '-NoProfile -ExecutionPolicy Bypass -File "{}"'; Start-Process -FilePath 'powershell.exe' -ArgumentList $childArgs -Verb RunAs -Wait -PassThru | Out-Null"#,
        ps_quote(&script_path.to_string_lossy())
    );
    let result = hidden_command("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script_arg])
        .output();

    let _ = std::fs::remove_file(&script_path);
    let output = result.map_err(|e| format!("Не вдалося відкрити системний запит UAC: {e}"))?;
    if !output.status.success() {
        let _ = outputs.iter().try_for_each(std::fs::remove_file);
        return Err("Операцію скасовано або Windows не надала права адміністратора. Підтверди запит UAC та повтори дію.".into());
    }

    let mut results = Vec::with_capacity(outputs.len());
    for out in &outputs {
        let contents = match std::fs::read_to_string(out) {
            Ok(value) => value,
            Err(error) => {
                let _ = outputs.iter().try_for_each(std::fs::remove_file);
                return Err(format!("Підвищений процес ZeroTier не створив результат команди ({}): {error}", out.display()));
            }
        };
        let _ = std::fs::remove_file(out);
        let text = contents.lines()
            .filter(|line| !line.starts_with("__OFFGRID_EXITCODE="))
            .collect::<Vec<_>>().join("\n");
        results.push(text.trim().trim_start_matches('\u{feff}').to_string());
    }
    Ok(results)
}

#[cfg(target_os = "windows")]
fn status_with_outputs(outputs: Vec<String>) -> ZeroTierStatus {
    let installed = cli_path().is_some();
    let mut status = ZeroTierStatus { supported: true, installed, service_running: service_running(), cli_available: true, node_id: local_node_id(), device_name: device_name(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: installed && autostart_enabled(), message: "ZeroTier працює. Дані мереж оновлено.".into() };
    if outputs.len() >= 3 {
        if outputs.iter().any(|value| value.to_lowercase().contains("authtoken.secret") || value.contains("401")) {
            status.cli_available = false;
            status.message = "ZeroTier відмовив у доступі до локального API навіть після підтвердження UAC. Перевір права файлу authtoken.secret та службу ZeroTierOneService.".into();
            return status;
        }
        let fields: Vec<String> = outputs[0].split_whitespace().map(str::to_string).collect();
        if fields.len() >= 4 { if fields[2].len() == 10 { status.node_id = fields[2].clone(); } status.version = fields[3].clone(); }
        status.networks = parse_networks(&outputs[1]);
        status.peers = parse_peers(&outputs[2]);
    }
    status
}

#[cfg(target_os = "windows")]
fn status_with_cli(elevated: bool) -> Result<ZeroTierStatus, String> {
    let installed = cli_path().is_some();
    let running = service_running();
    let mut status = ZeroTierStatus { supported: true, installed, service_running: running, cli_available: installed && running, node_id: local_node_id(), device_name: device_name(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: installed && autostart_enabled(), message: if !installed { "ZeroTier One не знайдено на цьому комп'ютері.".into() } else if !running { "ZeroTier встановлено, але системна служба не запущена.".into() } else { "ZeroTier працює.".into() } };
    if installed && running {
        let outputs = if elevated {
            run_cli_sequence_elevated(&[vec!["status".into()], vec!["listnetworks".into()], vec!["listpeers".into()]])?
        } else {
            vec![String::from_utf8_lossy(&run_cli(&["status"])?.stdout).to_string(), String::from_utf8_lossy(&run_cli(&["listnetworks"])?.stdout).to_string(), String::from_utf8_lossy(&run_cli(&["listpeers"])?.stdout).to_string()]
        };
        let fields: Vec<String> = outputs[0].split_whitespace().map(str::to_string).collect();
        if fields.len() >= 4 { if fields[2].len() == 10 { status.node_id = fields[2].clone(); } status.version = fields[3].clone(); }
        status.networks = parse_networks(&outputs[1]);
        status.peers = parse_peers(&outputs[2]);
        status.cli_available = true;
        status.message = if outputs[1].contains("200 listnetworks") && status.networks.is_empty() {
            format!("ZeroTier CLI відповів, але OffGrid не зміг розібрати список мереж. Відповідь CLI: {}", outputs[1].trim())
        } else if status.networks.is_empty() {
            "ZeroTier CLI доступний, але не повернув підключених мереж. Перевір авторизацію та стан мереж у ZeroTier.".into()
        } else {
            "ZeroTier працює. Дані мереж оновлено.".into()
        };
    }
    Ok(status)
}

fn status_sync() -> ZeroTierStatus {
    #[cfg(target_os = "windows")]
    {
        match status_with_cli(false) {
            Ok(status) => { cache_status(&status); status },
            Err(error) => {
                if let Some(mut cached) = cached_status() {
                    cached.service_running = service_running();
                    cached.autostart_enabled = cached.installed && autostart_enabled();
                    cached.message = format!("Показано останні отримані дані. Для актуалізації натисни «Оновити статус з правами Windows». Деталі: {error}");
                    cached
                } else {
                    let installed = cli_path().is_some();
                    let running = service_running();
                    ZeroTierStatus { supported: true, installed, service_running: running, cli_available: false, node_id: local_node_id(), device_name: device_name(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: installed && autostart_enabled(), message: format!("{} Для читання мереж ZeroTier потрібен дозвіл Windows. Натисни «Оновити статус з правами Windows» і підтверди UAC. Деталі: {error}", if running { "Служба ZeroTier запущена." } else { "Служба ZeroTier не запущена." }) }
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    { ZeroTierStatus { supported: false, installed: false, service_running: false, cli_available: false, node_id: local_node_id(), device_name: device_name(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: false, message: "Інтеграція ZeroTier наразі доступна лише у Windows-версії OffGrid.".into() } }
}

#[tauri::command]
pub async fn get_zerotier_status() -> ZeroTierStatus {
    tauri::async_runtime::spawn_blocking(status_sync).await.unwrap_or_else(|_| ZeroTierStatus { supported: cfg!(target_os = "windows"), installed: false, service_running: false, cli_available: false, node_id: local_node_id(), device_name: device_name(), version: String::new(), networks: Vec::new(), peers: Vec::new(), autostart_enabled: false, message: "Не вдалося перевірити ZeroTier у фоновому режимі.".into() })
}

#[tauri::command]
pub async fn refresh_zerotier_status_admin() -> Result<ZeroTierStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "windows")]
        { let status = status_with_cli(true)?; cache_status(&status); Ok(status) }
        #[cfg(not(target_os = "windows"))]
        { Err("Інтеграція доступна лише у Windows.".into()) }
    }).await.map_err(|e| format!("Помилка оновлення ZeroTier: {e}"))?
}

fn join_sync(network_id: String) -> Result<String, String> {
    let id = network_id.trim().to_string();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Network ID має містити рівно 16 шістнадцяткових символів.".into()); }
    #[cfg(target_os = "windows")]
    { if !service_running() { return Err("Служба ZeroTier не запущена. Запусти її кнопкою або вручну через Служби Windows.".into()); } let outputs = run_cli_sequence_elevated(&[vec!["join".into(), id.clone()], vec!["status".into()], vec!["listnetworks".into()], vec!["listpeers".into()]])?; if ["error", "authtoken.secret", "not found or readable", "401"].iter().any(|needle| outputs[0].to_lowercase().contains(needle)) { return Err(outputs[0].trim().to_string()); } let mut status = status_with_outputs(outputs[1..].to_vec()); status.service_running = true; cache_status(&status); Ok("Запит на підключення надіслано. Дані мереж оновлено. Якщо мережа приватна, власник має авторизувати цей пристрій у ZeroTier Central.".into()) }
    #[cfg(not(target_os = "windows"))]
    { let _ = id; Err("Інтеграція доступна лише у Windows.".into()) }
}
#[tauri::command]
pub async fn join_zerotier_network(network_id: String) -> Result<String, String> { tauri::async_runtime::spawn_blocking(move || join_sync(network_id)).await.map_err(|e| format!("Помилка фонового підключення: {e}"))? }

fn leave_sync(network_id: String) -> Result<String, String> {
    let id = network_id.trim().to_string();
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Некоректний Network ID.".into()); }
    #[cfg(target_os = "windows")]
    { let outputs = run_cli_sequence_elevated(&[vec!["leave".into(), id.clone()], vec!["status".into()], vec!["listnetworks".into()], vec!["listpeers".into()]])?; let mut status = status_with_outputs(outputs[1..].to_vec()); status.service_running = true; cache_status(&status); Ok("Пристрій від'єднано від мережі.".into()) }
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
