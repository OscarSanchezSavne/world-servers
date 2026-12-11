//! Best-effort public registry enrichment. Manual aliases are never changed.
use std::{collections::HashMap, io::Read, net::IpAddr, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{mpsc, Mutex}, time::{Duration, Instant}};
use bevy::prelude::*;
use crate::visualizer::{component::server::Server, resource::ip_directory::IpDirectory};

const CACHE_MAX: usize = 1024;
const SUCCESS_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const FAILURE_TTL: Duration = Duration::from_secs(15 * 60);
const RATE: Duration = Duration::from_secs(2);
const MAX_RESPONSE: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryInfo { pub organization: Option<String>, pub country: Option<String> }
struct Cached { result: Option<RegistryInfo>, created: Instant }
#[derive(Resource)]
pub struct PublicIpLookup {
    /// Turned off in the traffic panel if the user does not want third-party queries.
    pub enabled: bool,
    preference_path: PathBuf,
    cache: HashMap<String, Cached>,
    pending: Option<Mutex<mpsc::Receiver<(String, Result<Option<RegistryInfo>, String>)>>>,
    pub last_error: Option<String>,
    next_request: Instant,
}
impl Default for PublicIpLookup {
    fn default() -> Self { Self::from_path(crate::core::system::setup::config_path("".into()).join("shared").join("public-ip-lookup.conf")) }
}
impl PublicIpLookup {
    fn from_path(path: PathBuf) -> Self {
        let enabled = read_preference(&path);
        Self { enabled, preference_path: path, cache: HashMap::new(), pending: None, last_error: None, next_request: Instant::now() }
    }
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let parent = self.preference_path.parent().ok_or("Invalid settings path")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        std::fs::write(&self.preference_path, if enabled { "true\n" } else { "false\n" }).map_err(|e| e.to_string())?;
        self.enabled = enabled;
        Ok(())
    }
    pub fn info(&self, ip: &str) -> Option<&RegistryInfo> { self.cache.get(ip)?.result.as_ref() }
}

fn read_preference(path: &Path) -> bool {
    match std::fs::read_to_string(path) {
        Ok(value) => value.trim() == "true",
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Strictly exclude private, local, documentation and other non-public ranges.
fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a,b,c,_] = ip.octets();
            !(a == 0 || a == 10 || a == 127 || a >= 224 ||
                (a == 100 && (64..=127).contains(&b)) || (a == 169 && b == 254) ||
                (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) ||
                (a == 192 && b == 0 && (c == 0 || c == 2)) ||
                (a == 192 && b == 88 && c == 99) ||
                (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100))) ||
                (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            // Global unicast only; exclude special assignments, documentation and 6to4.
            (s[0] & 0xe000 == 0x2000) && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8)) && s[0] != 0x2002
        }
    }
}

pub fn update_public_ip_lookup(mut lookup: ResMut<PublicIpLookup>, directory: Res<IpDirectory>, servers: Query<&Server>) {
    if let Some(receiver) = &lookup.pending {
        let received = receiver.lock().ok().map(|rx| rx.try_recv());
        if let Some(Ok((ip, result))) = received {
            lookup.last_error = result.as_ref().err().cloned();
            let result = result.ok().flatten();
            if lookup.cache.len() >= CACHE_MAX {
                if let Some(oldest) = lookup.cache.iter().min_by_key(|(_, v)| v.created).map(|(k,_)| k.clone()) { lookup.cache.remove(&oldest); }
            }
            lookup.cache.insert(ip, Cached { result, created: Instant::now() });
            lookup.pending = None;
            lookup.next_request = Instant::now() + RATE;
        } else if matches!(received, Some(Err(mpsc::TryRecvError::Disconnected)) | None) {
            lookup.pending = None;
            lookup.last_error = Some("Public IP lookup worker stopped".into());
            lookup.next_request = Instant::now() + FAILURE_TTL;
        }
    }
    if !lookup.enabled || lookup.pending.is_some() || Instant::now() < lookup.next_request { return; }
    let now = Instant::now();
    let candidate = servers.iter().filter(|s| s.external && directory.alias(&s.ip).is_none())
        .find(|s| s.ip.parse::<IpAddr>().is_ok_and(public_ip) && lookup.cache.get(&s.ip)
            .is_none_or(|entry| now.duration_since(entry.created) >= if entry.result.is_some() { SUCCESS_TTL } else { FAILURE_TTL }))
        .map(|s| s.ip.clone());
    if let Some(ip) = candidate {
        let (tx, rx) = mpsc::channel();
        lookup.pending = Some(Mutex::new(rx));
        std::thread::spawn(move || { let result = fetch_registry(&ip); let _ = tx.send((ip, result)); });
    }
}

fn fetch_registry(ip: &str) -> Result<Option<RegistryInfo>, String> {
    let ip: IpAddr = ip.parse().map_err(|_| "Invalid IP")?;
    if !public_ip(ip) { return Ok(None); }
    // No shell interpolation or redirects; curl validates the HTTPS certificate.
    let url = format!("https://stat.ripe.net/data/whois/data.json?resource={ip}&sourceapp=worldservers");
    let mut child = start_registry_request(&url)?;
    let mut body = Vec::new();
    let read = child.stdout.take().ok_or("Missing curl output")?.take(MAX_RESPONSE + 1).read_to_end(&mut body);
    if read.is_err() || body.len() as u64 > MAX_RESPONSE { let _ = child.kill(); let _ = child.wait(); return Err("Registry response too large or incomplete".into()); }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() { return Err("Registry unavailable".into()); }
    parse_registry(&body)
}

fn start_registry_request(url: &str) -> Result<Child, String> {
    let mut command = Command::new("curl");
    command.args(["-q", "--fail", "--silent", "--show-error", "--max-time", "8", "--connect-timeout", "4", "--proto", "=https", "--max-filesize", "262144", url])
        .stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        // GUI applications must not flash a console for each lookup.
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return start_registry_request_windows(url),
            Err(error) => return Err(format!("Cannot start curl: {error}")),
        }
    }
    #[cfg(not(windows))]
    command.spawn().map_err(|error| format!("Cannot start curl: {error}"))
}

#[cfg(windows)]
fn start_registry_request_windows(url: &str) -> Result<Child, String> {
    use std::os::windows::process::CommandExt;
    // URL is supplied through the environment, not embedded in the script.
    // No redirects are followed and the response is capped while streaming.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$request = [Net.HttpWebRequest]::Create($env:WORLDSERVERS_LOOKUP_URL)
$request.AllowAutoRedirect = $false
$request.Timeout = 8000
$request.ReadWriteTimeout = 8000
$response = $request.GetResponse()
try {
  if ([int]$response.StatusCode -ne 200) { throw 'Registry unavailable' }
  $stream = $response.GetResponseStream()
  try {
    $output = [Console]::OpenStandardOutput()
    $buffer = New-Object byte[] 8192
    $total = 0
    while (($count = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
      $total += $count
      if ($total -gt 262144) { throw 'Registry response too large' }
      $output.Write($buffer, 0, $count)
    }
  } finally { $stream.Dispose() }
} finally { $response.Dispose() }
"#;
    Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("WORLDSERVERS_LOOKUP_URL", url)
        .stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn().map_err(|error| format!("Cannot start public IP lookup: {error}"))
}

fn parse_registry(body: &[u8]) -> Result<Option<RegistryInfo>, String> {
    let json: serde_json::Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if json["status"] != "ok" { return Err("Registry returned an error".into()); }
    let mut organization = None;
    let mut country = None;
    if let Some(records) = json["data"]["records"].as_array() {
        for record in records.iter().filter_map(|r| r.as_array()) {
            for entry in record {
                let (Some(key), Some(value)) = (entry["key"].as_str(), entry["value"].as_str()) else { continue };
                let value: String = value.chars().filter(|c| !c.is_control()).take(100).collect();
                let value = value.trim();
                if value.is_empty() { continue; }
                match key.to_ascii_lowercase().as_str() {
                    "org-name" | "orgname" | "netname" if organization.is_none() => organization = Some(value.to_owned()),
                    "country" if country.is_none() && value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic()) => country = Some(value.to_ascii_uppercase()),
                    _ => {}
                }
            }
        }
    }
    Ok(if organization.is_some() || country.is_some() { Some(RegistryInfo { organization, country }) } else { None })
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn preference_persists_between_sessions() {
        let path = std::env::temp_dir().join(format!("worldservers-lookup-{}", uuid::Uuid::new_v4()));
        let mut state = PublicIpLookup::from_path(path.clone());
        assert!(state.enabled);
        state.set_enabled(false).unwrap();
        assert!(!PublicIpLookup::from_path(path.clone()).enabled);
        state.set_enabled(true).unwrap();
        assert!(PublicIpLookup::from_path(path.clone()).enabled);
        std::fs::remove_file(path).unwrap();
    }
    #[test] fn disconnected_worker_is_released() {
        use crate::visualizer::resource::ip_directory::IpDirectory;
        let (sender, receiver) = mpsc::channel();
        drop(sender);
        let mut lookup = PublicIpLookup::from_path(std::env::temp_dir().join(format!("worldservers-lookup-{}", uuid::Uuid::new_v4())));
        lookup.pending = Some(Mutex::new(receiver));
        let mut app = App::new();
        app.insert_resource(lookup).insert_resource(IpDirectory::default());
        app.add_systems(Update, update_public_ip_lookup);
        app.update();
        let lookup = app.world().resource::<PublicIpLookup>();
        assert!(lookup.pending.is_none());
        assert!(lookup.last_error.is_some());
    }
    #[test] fn excludes_non_public_addresses() {
        for ip in ["127.0.0.1", "10.1.2.3", "100.64.1.1", "192.0.2.4", "198.51.100.1", "203.0.113.1", "::1", "fe80::1", "fc00::1", "2001:db8::1", "::ffff:8.8.8.8"] { assert!(!public_ip(ip.parse().unwrap()), "{ip}"); }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] { assert!(public_ip(ip.parse().unwrap()), "{ip}"); }
    }
    #[test] fn parses_whois_without_treating_it_as_hostname() {
        let data = br#"{"status":"ok","data":{"records":[[{"key":"netname","value":"EXAMPLE-NET"},{"key":"country","value":"co"}]]}}"#;
        assert_eq!(parse_registry(data).unwrap(), Some(RegistryInfo { organization: Some("EXAMPLE-NET".into()), country: Some("CO".into()) }));
    }
}
