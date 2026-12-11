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
fn system_sc_path() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32/sc.exe")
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
        let id = fields[2];
        if id.len() != 10 || !id.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
        let path = fields.get(6).copied().unwrap_or("-");
        if fields[3].eq_ignore_ascii_case("PLANET") || path.to_ascii_uppercase().contains("PLANET") { return None; }
        Some(ZeroTierPeer { id: id.to_string(), role: fields[3].to_string(), latency: fields[4].to_string(), version: fields[5].to_string(), path: path.to_string() })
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
#[derive(serde::Serialize, serde::Deserialize)]
struct ZeroTierHelperJob {
    commands: Vec<ZeroTierHelperCommand>,
    response_path: PathBuf,
}

#[cfg(target_os = "windows")]
#[derive(serde::Serialize, serde::Deserialize)]
struct ZeroTierHelperCommand {
    program: PathBuf,
    args: Vec<String>,
}

#[cfg(target_os = "windows")]
#[derive(serde::Serialize, serde::Deserialize)]
struct ZeroTierHelperResponse {
    outputs: Vec<String>,
    error: Option<String>,
}

#[cfg(target_os = "windows")]
fn run_cli_sequence_elevated(commands: &[Vec<String>]) -> Result<Vec<String>, String> {
    let cli = cli_path().ok_or_else(|| "Не знайдено zerotier-cli. Перевір, чи встановлено ZeroTier One.".to_string())?;
    let mut helper_commands = Vec::with_capacity(commands.len());
    for args in commands {
        if args.iter().any(|arg| arg.contains('\r') || arg.contains('\n') || arg.contains('\0')) {
            return Err("Некоректний аргумент команди ZeroTier.".into());
        }
        helper_commands.push(ZeroTierHelperCommand { program: cli.clone(), args: args.clone() });
    }
    run_elevated_helper(helper_commands)
}

// Native Windows elevation: the same GUI executable is relaunched with a private
// helper argument. No PowerShell or visible console is involved.
#[cfg(target_os = "windows")]
fn run_elevated_helper(commands: Vec<ZeroTierHelperCommand>) -> Result<Vec<String>, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32, f_mask: u32, hwnd: *mut std::ffi::c_void,
        lp_verb: *const u16, lp_file: *const u16, lp_parameters: *const u16,
        lp_directory: *const u16, n_show: i32, h_inst_app: *mut std::ffi::c_void,
        lp_id_list: *mut std::ffi::c_void, lp_class: *const u16,
        hkey_class: *mut std::ffi::c_void, dw_hot_key: u32,
        h_icon_or_monitor: *mut std::ffi::c_void, h_process: *mut std::ffi::c_void,
    }
    #[link(name = "shell32")]
    extern "system" { fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32; }
    #[link(name = "kernel32")]
    extern "system" {
        fn WaitForSingleObject(handle: *mut std::ffi::c_void, millis: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut std::ffi::c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        fn GetLastError() -> u32;
    }

    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let base = format!("offgrid-zt-helper-{}-{stamp}", std::process::id());
    let job_path = std::env::temp_dir().join(format!("{base}.json"));
    let response_path = std::env::temp_dir().join(format!("{base}.result.json"));
    let job = ZeroTierHelperJob { commands, response_path: response_path.clone() };
    let serialized = serde_json::to_vec(&job).map_err(|e| format!("Не вдалося підготувати операцію ZeroTier: {e}"))?;
    std::fs::write(&job_path, serialized).map_err(|e| format!("Не вдалося створити запит ZeroTier: {e}"))?;

    let exe = std::env::current_exe().map_err(|e| format!("Не вдалося визначити шлях OffGrid: {e}"))?;
    let wide = |value: &std::ffi::OsStr| -> Vec<u16> { value.encode_wide().chain(std::iter::once(0)).collect() };
    let verb = wide(std::ffi::OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let params_string = format!("--offgrid-zerotier-helper \"{}\"", job_path.to_string_lossy());
    let params = wide(std::ffi::OsStr::new(&params_string));
    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: 0x00000040, // SEE_MASK_NOCLOSEPROCESS
        hwnd: ptr::null_mut(), lp_verb: verb.as_ptr(), lp_file: file.as_ptr(),
        lp_parameters: params.as_ptr(), lp_directory: ptr::null(), n_show: 0, // SW_HIDE
        h_inst_app: ptr::null_mut(), lp_id_list: ptr::null_mut(), lp_class: ptr::null(),
        hkey_class: ptr::null_mut(), dw_hot_key: 0, h_icon_or_monitor: ptr::null_mut(),
        h_process: ptr::null_mut(),
    };
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if launched == 0 {
        let error = unsafe { GetLastError() };
        let _ = std::fs::remove_file(&job_path);
        return Err(if error == 1223 { "Операцію скасовано: дозвіл адміністратора не надано.".into() } else { format!("Не вдалося запросити права Windows (код {error}).") });
    }
    let process = info.h_process;
    if process.is_null() {
        let _ = std::fs::remove_file(&job_path);
        return Err("Windows не повернула дескриптор допоміжного процесу ZeroTier.".into());
    }
    unsafe { WaitForSingleObject(process, 0xFFFF_FFFF); }
    let mut exit_code = 1u32;
    unsafe { GetExitCodeProcess(process, &mut exit_code); CloseHandle(process); }
    let _ = std::fs::remove_file(&job_path);
    if exit_code != 0 {
        let _ = std::fs::remove_file(&response_path);
        return Err("Допоміжний процес ZeroTier завершився з помилкою. Перевір службу ZeroTier та права доступу до authtoken.secret.".into());
    }
    let response_bytes = std::fs::read(&response_path).map_err(|e| format!("Не вдалося прочитати результат ZeroTier: {e}"))?;
    let _ = std::fs::remove_file(&response_path);
    let response: ZeroTierHelperResponse = serde_json::from_slice(&response_bytes).map_err(|e| format!("Некоректна відповідь допоміжного процесу ZeroTier: {e}"))?;
    if let Some(error) = response.error { return Err(error); }
    Ok(response.outputs)
}

#[cfg(target_os = "windows")]
pub fn run_zerotier_helper_mode(args: &[String]) -> bool {
    if args.get(1).map(String::as_str) != Some("--offgrid-zerotier-helper") { return false; }
    let mut response_path_for_error: Option<PathBuf> = None;
    let exit_code = (|| -> Result<(), String> {
        let job_path = args.get(2).ok_or_else(|| "Не вказано файл завдання.".to_string())?;
        let supplied_job = PathBuf::from(job_path);
        let temp_root = std::env::temp_dir();
        if supplied_job.parent() != Some(temp_root.as_path()) || !supplied_job.file_name().and_then(|v| v.to_str()).map(|v| v.starts_with("offgrid-zt-helper-") && v.ends_with(".json")).unwrap_or(false) {
            return Err("Недозволене розташування завдання ZeroTier.".into());
        }
        let job: ZeroTierHelperJob = serde_json::from_slice(&std::fs::read(&supplied_job).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        response_path_for_error = Some(job.response_path.clone());
        if job.commands.is_empty() || job.commands.len() > 4 || job.response_path.parent() != Some(temp_root.as_path()) {
            return Err("Некоректне завдання ZeroTier.".into());
        }
        let allowed_cli = cli_path();
        if !job.response_path.file_name().and_then(|v| v.to_str()).map(|v| v.starts_with("offgrid-zt-helper-") && v.ends_with(".result.json")).unwrap_or(false) {
            return Err("Недозволений файл результату ZeroTier.".into());
        }
        let mut outputs = Vec::with_capacity(job.commands.len());
        for command in job.commands {
            let path = command.program;
            let is_cli = allowed_cli.as_ref().map(|allowed| allowed == &path).unwrap_or(false);
            let is_sc = path == system_sc_path();
            let allowed_cli_args = if command.args.len() == 1 {
                matches!(command.args[0].as_str(), "status" | "listnetworks" | "listpeers")
            } else if command.args.len() == 2 {
                matches!(command.args[0].as_str(), "join" | "leave")
                    && command.args[1].len() == 16
                    && command.args[1].chars().all(|c| c.is_ascii_hexdigit())
            } else { false };
            let allowed_sc_args = (command.args.len() == 2 && command.args[0] == "start" && command.args[1] == "ZeroTierOneService")
                || (command.args.len() == 4 && command.args[0] == "config" && command.args[1] == "ZeroTierOneService" && command.args[2] == "start=" && matches!(command.args[3].as_str(), "auto" | "demand"));
            if !((is_cli && allowed_cli_args) || (is_sc && allowed_sc_args)) {
                return Err("Допоміжний процес відхилив невідому команду. Дозволені лише операції ZeroTier.".into());
            }
            let result = if path.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("bat")).unwrap_or(false) {
                hidden_command("cmd.exe").arg("/D").arg("/C").arg(&path).args(&command.args).output()
            } else { hidden_command(&path).args(&command.args).output() };
            let output = result.map_err(|e| format!("Не вдалося виконати {}: {e}", path.display()))?;
            let mut text = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.trim().is_empty() { if !text.is_empty() { text.push('\n'); } text.push_str(stderr.trim()); }
            if !output.status.success() {
                return Err(if text.trim().is_empty() { format!("Команда завершилася з кодом {}.", output.status) } else { text.trim().to_string() });
            }
            outputs.push(text.trim().trim_start_matches('\u{feff}').to_string());
        }
        let response = ZeroTierHelperResponse { outputs, error: None };
        let bytes = serde_json::to_vec(&response).map_err(|e| e.to_string())?;
        std::fs::write(&job.response_path, bytes).map_err(|e| e.to_string())?;
        Ok(())
    })();
    match exit_code {
        Ok(()) => std::process::exit(0),
        Err(error) => {
            let response = ZeroTierHelperResponse { outputs: Vec::new(), error: Some(error) };
            if let (Ok(bytes), Some(response_path)) = (serde_json::to_vec(&response), response_path_for_error) {
                if std::fs::write(response_path, bytes).is_ok() { std::process::exit(0); }
            }
            std::process::exit(1)
        }
    }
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
      run_elevated_helper(vec![ZeroTierHelperCommand { program: system_sc_path(), args: vec!["start".into(), "ZeroTierOneService".into()] }])?;
      Ok("Службу ZeroTier запущено. Статус буде оновлено автоматично.".into()) }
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
    { if cli_path().is_none() { return Err("ZeroTier One не встановлено.".into()); } let mode = if enabled { "auto" } else { "demand" }; run_elevated_helper(vec![ZeroTierHelperCommand { program: system_sc_path(), args: vec!["config".into(), "ZeroTierOneService".into(), "start=".into(), mode.into()] }])?; Ok("Налаштування автозапуску ZeroTier оновлено.".into()) }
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
