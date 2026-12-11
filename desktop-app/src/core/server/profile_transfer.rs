//! Portable, compressed profile transfer. Archives contain one TOML document,
//! not filesystem paths to extract, and never contain private key files.
use std::{fs::OpenOptions, io::{Read, Write}, path::{Path, PathBuf}};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use super::manager::Server;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SERVERS: usize = 5000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortableProfile {
    version: u32,
    name: String,
    includes_secrets: bool,
    servers: Vec<Server>,
}

fn valid_servers(servers: &[Server]) -> Result<(), String> {
    if servers.len() > MAX_SERVERS { return Err("Profile contains too many servers".into()); }
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    let mut ips = std::collections::HashSet::new();
    for s in servers {
        if s.uuid.is_none() || s.server_name.trim().is_empty() || s.server_ip.parse::<std::net::IpAddr>().is_err() || s.server_port == 0 || s.ssh_user.trim().is_empty() {
            return Err("Profile contains an invalid server".into());
        }
        if !ids.insert(s.uuid) || !names.insert(&s.server_name) || !ips.insert(&s.server_ip) {
            return Err("Profile contains duplicate server IDs, names or IPs".into());
        }
    }
    Ok(())
}

pub fn export(source: &Path, destination: &Path, include_secrets: bool) -> Result<(), String> {
    let metadata = std::fs::metadata(source).map_err(|e| format!("Cannot inspect profile: {e}"))?;
    if metadata.len() > MAX_BYTES { return Err("Profile is too large to export".into()); }
    let mut servers = Server::read_profile(source)?;
    valid_servers(&servers)?;
    if !include_secrets {
        for server in &mut servers { server.password.clear(); server.passphrase.clear(); }
    }
    let profile = PortableProfile {
        version: VERSION,
        name: source.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        includes_secrets: include_secrets,
        servers,
    };
    let content = toml::to_string(&profile).map_err(|e| format!("Cannot encode profile: {e}"))?;
    if content.len() as u64 > MAX_BYTES { return Err("Profile is too large to export".into()); }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(destination).map_err(|e| format!("Cannot create archive (existing files are not overwritten): {e}"))?;
    let result = (|| -> std::io::Result<()> {
        let mut encoder = GzEncoder::new(file, Compression::default());
        encoder.write_all(content.as_bytes())?;
        encoder.finish()?.sync_all()
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(destination);
        return Err(format!("Cannot write archive: {error}"));
    }
    Ok(())
}

fn safe_name(name: &str) -> String {
    let result: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ')).take(80).collect();
    let result = result.trim();
    if result.is_empty() { "Imported profile".into() } else { result.into() }
}

/// Import into a new file without modifying an existing or active profile.
pub fn import(archive: &Path, config_dir: &Path) -> Result<(PathBuf, bool), String> {
    let file = std::fs::File::open(archive).map_err(|e| format!("Cannot open archive: {e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES { return Err("Archive is too large".into()); }
    let mut text = String::new();
    MultiGzDecoder::new(file).take(MAX_BYTES + 1).read_to_string(&mut text)
        .map_err(|e| format!("Cannot decompress archive: {e}"))?;
    if text.len() as u64 > MAX_BYTES { return Err("Uncompressed profile is too large".into()); }
    let profile: PortableProfile = toml::from_str(&text).map_err(|e| format!("Invalid portable profile: {e}"))?;
    if profile.version != VERSION { return Err(format!("Unsupported profile version: {}", profile.version)); }
    valid_servers(&profile.servers)?;
    if !profile.includes_secrets && profile.servers.iter().any(|server| !server.password.is_empty() || !server.passphrase.is_empty()) {
        return Err("Archive contains credentials despite claiming to exclude them".into());
    }
    std::fs::create_dir_all(config_dir).map_err(|e| format!("Cannot create profile directory: {e}"))?;
    let name = safe_name(&profile.name);
    for number in 1..=10_000 {
        let suffix = if number == 1 { " imported".to_string() } else { format!(" imported {number}") };
        let destination = config_dir.join(format!("{name}{suffix}.toml"));
        if destination.exists() { continue; }
        match Server::save_profile(&destination, &profile.servers) {
            Ok(()) => return Ok((destination, profile.includes_secrets)),
            Err(_) if destination.exists() => continue,
            Err(error) => return Err(error),
        }
    }
    Err("Cannot find an unused profile name".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    fn dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("worldservers-transfer-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap(); dir
    }
    fn server() -> Server { Server { uuid: Some(Uuid::new_v4()), server_name: "web".into(), server_ip: "192.0.2.1".into(), server_port: 22, ssh_user: "admin".into(), use_password: true, password: "private-password".into(), private_key_path: "/path/to/key".into(), use_passphrase: true, passphrase: "private-passphrase".into() } }
    #[test]
    fn portable_round_trip_strips_secrets_by_default_and_never_overwrites() {
        let dir = dir();
        let original = dir.join("servers.toml");
        Server::save_profile(&original, &[server()]).unwrap();
        let archive = dir.join("export.toml.gz");
        export(&original, &archive, false).unwrap();
        assert!(export(&original, &archive, false).is_err());
        let (a, secrets) = import(&archive, &dir).unwrap();
        let (b, _) = import(&archive, &dir).unwrap();
        assert!(!secrets && a != b && original.exists());
        let imported = Server::read_profile(&a).unwrap();
        assert_eq!(imported[0].password, "");
        assert_eq!(imported[0].passphrase, "");
        assert_eq!(imported[0].private_key_path, "/path/to/key");
        assert_eq!(Server::read_profile(&original).unwrap()[0].password, "private-password");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn optional_secrets_round_trip_and_corrupt_archives_are_rejected() {
        let dir = dir();
        let original = dir.join("profile.toml");
        Server::save_profile(&original, &[server()]).unwrap();
        let archive = dir.join("export.toml.gz");
        export(&original, &archive, true).unwrap();
        let (path, secrets) = import(&archive, &dir).unwrap();
        assert!(secrets);
        assert_eq!(Server::read_profile(&path).unwrap()[0].password, "private-password");
        std::fs::write(&archive, b"broken archive").unwrap();
        assert!(import(&archive, &dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn archive_name_cannot_escape_directory_and_decompressed_size_is_limited() {
        let dir = dir();
        let archive = dir.join("attack.gz");
        let mut safe_server = server();
        safe_server.password.clear();
        safe_server.passphrase.clear();
        let portable = PortableProfile { version: 1, name: "../../outside".into(), includes_secrets: false, servers: vec![safe_server] };
        let mut gzip = GzEncoder::new(std::fs::File::create(&archive).unwrap(), Compression::default());
        gzip.write_all(toml::to_string(&portable).unwrap().as_bytes()).unwrap(); gzip.finish().unwrap();
        let (path, _) = import(&archive, &dir).unwrap();
        assert_eq!(path.parent().unwrap(), dir);
        let mut gzip = GzEncoder::new(std::fs::File::create(&archive).unwrap(), Compression::default());
        gzip.write_all(&vec![b'a'; MAX_BYTES as usize + 1]).unwrap(); gzip.finish().unwrap();
        assert!(import(&archive, &dir).unwrap_err().contains("too large"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
