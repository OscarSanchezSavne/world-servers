use std::{io::{Read, Write}, net::TcpStream, path::Path, sync::{Mutex, mpsc::Sender}, thread, time::Duration};

use serde::{Deserialize, Serialize};
use ssh2::{CheckResult, ExtendedData, KnownHostFileKind, Session};
use uuid::Uuid;

use crate::{core::system::{self, crypto, setup}, ui::utilities::{self, ExecutionState, ServerMetrics, ServerTraffic}};

type SshResult<T> = Result<T, String>;
static PROFILE_WRITE_LOCK: Mutex<()> = Mutex::new(());

// /proc/stat counters are cumulative CPU ticks. Calculate usage from two
// samples instead of relying on top's locale- and version-dependent columns.
// Guest time is already included in user/nice and must not be counted twice.
pub(crate) const CPU_METRIC_COMMAND: &str = r#"{ head -n 1 /proc/stat; sleep 1; head -n 1 /proc/stat; } | LC_ALL=C awk '
NR <= 2 {
    if ($1 != "cpu" || NF < 5) { invalid=1; next; }
    for (i=2; i<=9; i++) {
        value = (i <= NF ? $i : "0");
        if (value !~ /^[0-9]+$/) invalid=1;
        if (NR == 1) first[i]=value+0;
        else {
            delta=(value+0)-first[i];
            if (delta < 0) invalid=1;
            total+=delta;
            if (i == 5 || i == 6) idle+=delta;
        }
    }
}
END {
    if (NR != 2 || invalid || total <= 0 || idle > total) print "cpu=unavailable";
    else printf "cpu=%.6f\n", 100*(total-idle)/total;
}'"#;

// Report the filesystem containing `/`, including container overlay filesystems.
// Missing, invalid, or zero-sized output must never be interpreted as 0% usage.
const ROOT_DISK_METRIC_COMMAND: &str = r#"LC_ALL=C df -P -k / | awk '
NR == 2 && $2 ~ /^[0-9]+$/ && $3 ~ /^[0-9]+$/ && $2 > 0 && $3 <= $2 {
    print "disk=" $3 / $2;
    found=1;
}
END { if (!found) print "disk=unavailable"; }'"#;

// Write beside the destination so that replacement is a single filesystem operation.
fn write_profile_atomic(path: &Path, content: &str, create_only: bool) -> Result<(), String> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let temporary = parent.join(format!(".worldservers-{}.tmp", Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if create_only {
            // Unlike rename, a hard link fails atomically if the destination exists.
            std::fs::hard_link(&temporary, path)?;
            let _ = std::fs::remove_file(&temporary);
        } else {
            std::fs::rename(&temporary, path)?;
        }
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temporary); }
    result.map_err(|e| format!("Cannot save profile: {e}"))
}

fn read_existing_profile(path: &Path) -> Result<Vec<Server>, String> {
    match std::fs::metadata(path) {
        Ok(_) => Server::read_profile(path).map_err(|error| format!("{error}; existing profile was left unchanged")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Cannot inspect profile: {e}")),
    }
}

fn write_servers(path: &Path, servers: Vec<Server>) -> Result<(), String> {
    let content = toml::to_string(&ServersList { servers }).map_err(|e| e.to_string())?;
    let protected = crypto::protect(&content)?;
    write_profile_atomic(path, &protected, false)
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Server{
    pub uuid: Option<Uuid>,
    pub server_name: String,
    pub server_ip: String,
    pub server_port: u16,
    pub ssh_user: String,
    pub use_password: bool,
    pub password: String,
    pub private_key_path: String,
    pub use_passphrase: bool,
    pub passphrase: String,
}

#[derive(Debug, Clone)]
pub struct ValidatedServer{
    pub server: Server,
    pub execution_channel: Option<std::sync::mpsc::Sender::<ExecutionState>>,
}


impl Default for Server {
    fn default() -> Self {
        Self {
            uuid: None,
            server_name: "".to_string(),
            server_ip: "".to_string(),
            server_port: 0,
            ssh_user: "".to_string(),
            use_password: false,
            password: "".to_string(),
            private_key_path: "".to_string(),
            use_passphrase: false,
            passphrase: "".to_string(),
        }
    }
}


#[derive(Serialize, Deserialize)]
struct ServersList {
    servers: Vec<Server>,
}

fn run_short_ssh_command(session: &Session, command: &str) -> Result<(i32, String), String> {
    let mut channel = session.channel_session().map_err(|e| e.to_string())?;
    // libssh2 considers the channel non-EOF while either stream has unread
    // data. Reading stdout to completion before stderr can therefore block
    // until the socket timeout, even when the remote command has finished.
    channel.handle_extended_data(ExtendedData::Merge).map_err(|e| e.to_string())?;
    channel.exec(command).map_err(|e| e.to_string())?;
    let mut output = String::new();
    channel.read_to_string(&mut output).map_err(|e| e.to_string())?;
    channel.wait_close().map_err(|e| e.to_string())?;
    // SSH can report termination by signal instead of an exit status.
    if let Some(signal) = channel.exit_signal().map_err(|e| e.to_string())?.exit_signal {
        return Err(format!("Remote command terminated by signal {signal}"));
    }
    let status = channel.exit_status().map_err(|e| e.to_string())?;
    Ok((status, output))
}

// Non-interactive SSH sessions may omit the system administration directories
// from PATH even though tcpdump and ip are installed there.
fn network_command(command: &str) -> String {
    format!("PATH=\"${{PATH:+$PATH:}}/usr/sbin:/sbin:/usr/bin:/bin\"; export PATH; {command}")
}

impl Server {

    pub fn read_profile(path: &Path) -> Result<Vec<Server>, String> {
        let content = std::fs::read_to_string(path).map_err(|e| format!("Cannot read profile: {e}"))?;
        toml::from_str::<ServersList>(&content)
            .or_else(|_| toml::from_str::<ServersList>(&crypto::deobfuscate(&content)))
            .map(|list| list.servers)
            .map_err(|_| "Invalid profile or profile created on another machine".to_string())
    }

    pub fn save_profile(path: &Path, servers: &[Server]) -> Result<(), String> {
        let content = toml::to_string(&ServersList { servers: servers.to_vec() }).map_err(|e| e.to_string())?;
        let protected = crypto::protect(&content)?;
        write_profile_atomic(path, &protected, true)
    }

    /// Import a plaintext TOML profile or one obfuscated on this machine.
    /// Existing entries are preserved, and conflicting profiles are rejected.
    pub fn import_profile(path: &Path) -> Result<usize, String> {
        let content = std::fs::read_to_string(path).map_err(|e| format!("Cannot read profile: {e}"))?;
        let parsed = toml::from_str::<ServersList>(&content)
            .or_else(|_| toml::from_str::<ServersList>(&crypto::deobfuscate(&content)))
            .map_err(|_| "Invalid profile or profile created on another machine".to_string())?;
        let config = setup::config_path("servers.toml".into());
        let _guard = PROFILE_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut servers = read_existing_profile(&config)?;
        let count = parsed.servers.len();
        for server in parsed.servers {
            if server.uuid.is_none() || server.server_name.trim().is_empty() || server.server_ip.parse::<std::net::IpAddr>().is_err() || server.server_port == 0 || server.ssh_user.trim().is_empty() {
                return Err("Profile contains an invalid server".into());
            }
            if servers.iter().any(|existing| existing.uuid == server.uuid || existing.server_name == server.server_name || existing.server_ip == server.server_ip) {
                return Err(format!("Server '{}' conflicts with an existing server", server.server_name));
            }
            servers.push(server);
        }
        write_servers(&config, servers)?;
        Ok(count)
    }

    pub fn get_servers() -> Vec<Server> {

        let path= system::setup::config_path(
            "servers.toml".to_string()
        );
        
        if !path.exists() {
            return Vec::new();
        }

        Self::read_profile(&path).unwrap_or_default()
    }


    pub fn validate(self) -> Result<ValidatedServer, String> {
        if self.server_name.trim().is_empty() {
            return Err("Server Name is required".into());
        }
        if self.server_ip.trim().is_empty() {
            return Err("Server IP address is required".into());
        }

        if self.server_ip.parse::<std::net::IpAddr>().is_err() {
            return Err("Invalid IP address format".into());
        }
        
        let servers = read_existing_profile(&setup::config_path("servers.toml".into()))?;
        if let Some(_) = self.uuid{
            if servers.iter().any(
                |s| s.server_name == self.server_name && s.uuid != self.uuid
            ) {
                return Err("A server with this name already exists".into());
            }
            if servers.iter().any(
                |s| s.server_ip == self.server_ip && s.uuid != self.uuid
            ) {
                return Err("A server with this IP address already exists".into());
            }
        }else{
            if servers.iter().any(|s| s.server_name == self.server_name) {
                return Err("A server with this name already exists".into());
            }
            if servers.iter().any(|s| s.server_ip == self.server_ip) {
                return Err("A server with this IP address already exists".into());
            }
        }

        if self.server_port == 0 {
            return Err("Port must be between 1 and 65535".into());
        }

        if self.ssh_user.trim().is_empty() {
            return Err("SSH username is required".into());
        }

        if self.use_password {
            if self.password.trim().is_empty() {
                return Err("Password is required".into());
            }
        }else{
            if self.private_key_path.trim().is_empty() {
                return Err("Private key path is required".into());
            }
            let expanded = expand_path(&self.private_key_path);
            if !expanded.exists() {
                return Err(format!(
                    "SSH key file not found at: {}",
                    expanded.display()
                ));
            }
            if self.use_passphrase {
                if self.passphrase.trim().is_empty() {
                    return Err("Passphrase is required when enabled".into());
                }
            }
        }
        Ok(ValidatedServer{
            server: self,
            execution_channel: None
        })
    }


    fn test_ssh_connection(&self, tx: Sender<ExecutionState>){
        let server_uuid= self.uuid.unwrap().clone();
        tx.send(ExecutionState::Message(server_uuid, "Start connection".to_string())).unwrap();

        let session= self.open_session(Some(&tx)).unwrap_or_else(|error| panic!("{}", error));
        let command = network_command("command -v tcpdump");
        let (exit_code, output) = run_short_ssh_command(&session, &command)
            .unwrap_or_else(|error| panic!("Could not check tcpdump: {error}"));

        if exit_code == 0 && !output.trim().is_empty() {
            tx.send(ExecutionState::Message(server_uuid, format!("Tcpdump installed at: {}", output.trim()))).unwrap();
        } else {
            tx.send(ExecutionState::Message(server_uuid, "Tcpdump was not found; traffic capture may be unavailable".into())).ok();
        }
        
        tx.send(ExecutionState::Message(server_uuid, format!("Connection to server successful"))).unwrap();

    }


    pub fn async_test_ssh_connection(self, sender: Sender<ExecutionState>){
        let prefix = setup::get_config_prefix();
        let server_uuid= self.uuid.unwrap().clone();
        thread::spawn(move || {
            setup::set_config_prefix(prefix);

            let sender_result= sender.clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.test_ssh_connection(sender);
            }));

            let outcome = match result {
                Ok(_) => {
                    ExecutionState::Done(server_uuid)
                },
                Err(e) => {
                    ExecutionState::Error(server_uuid, utilities::parse_error(e))
                }
            };
            if let Err(e) = sender_result.send(outcome) {
                eprintln!("[Warning] Failed to send execution result: {}", e);
            }
        });
    }

    pub fn delete(&self) -> Result<(), String>
    {
        let _guard = PROFILE_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = setup::config_path("servers.toml".into());
        let mut servers = read_existing_profile(&path)?;
        servers.retain(|s| s.uuid != self.uuid);
        write_servers(&path, servers)
    }

    pub fn run_tcpdump(&self, tx: &std::sync::mpsc::SyncSender<ServerTraffic>, inbound: bool) {
        let server_uuid = self.uuid.unwrap().clone();
        let session = match self.open_session(None) {
            Ok(session) => session,
            Err(error) => {
                let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, error));
                return;
            }
        };
        // A live capture can legitimately have no packets for a long time.
        session.set_timeout(0);

        let direction = if inbound { "inbound" } else { "outbound" };
        let command = network_command(&format!("LC_ALL=C sudo -n \"$(command -v tcpdump)\" -i $(ip -o -4 route show to default | awk 'NR == 1 {{print $5}}') -nn -tt -l {direction} and not port {}", self.server_port));

        let mut channel = match session.channel_session() {
            Ok(channel) => channel,

            Err(e) => {
                let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, format!("Unable to open SSH channel: {}", e)));
                return;
            }
        };

        if let Err(e) = channel.handle_extended_data(ExtendedData::Merge) {
            let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, format!("Unable to merge stderr: {}", e)));
            return;
        }

        if let Err(e) = channel.exec(&command) {
            let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, format!("Unable to start tcpdump: {}", e)));
            return;
        }

        println!("{} tcpdump started, streaming packets...", server_uuid);

        let mut buf = [0u8; 4096];
        let mut leftover = String::new();
        let mut started = false;
        let mut diagnostics = String::new();
        let mut read_failed = false;
        loop {
            match channel.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    leftover.push_str(&String::from_utf8_lossy(&buf[..n]));
                    while let Some(pos) = leftover.find('\n') {
                        let line = leftover[..pos].trim().to_string();
                        leftover = leftover[pos + 1..].to_string();

                        if line.is_empty() {
                            continue;
                        }

                        if line.contains("listening on ") {
                            if !started { let _ = tx.send(ServerTraffic::Started(server_uuid, inbound)); started = true; }
                            continue;
                        }

                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() < 6 || parts[1] != "IP" {
                            if diagnostics.len() < 2048 { diagnostics.push_str(&format!("{}\n", line)); }
                            continue;
                        }
                        if !started { let _ = tx.send(ServerTraffic::Started(server_uuid, inbound)); started = true; }

                        let dst_ip = tcpdump_ip(parts[4]);
                        let src_ip = tcpdump_ip(parts[2]);

                        let size = parts
                            .windows(2)
                            .find(|w| w[0] == "length")
                            .and_then(|w| w[1].parse::<u64>().ok())
                            .unwrap_or(0);

                        let packet = utilities::TcpdumpPacket {src_ip, dst_ip, size, inbound, internal: None};
                        let event = if size == 0 { ServerTraffic::Activity(server_uuid, packet) }
                            else { ServerTraffic::Package(server_uuid, packet) };
                        if tx.send(event).is_err() { return; }
                    }
                }
                Err(e) => {
                    let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, format!("tcpdump read error: {}", e)));
                    read_failed = true;
                    break;
                }
            }
        }

        let _ = channel.close();
        let _ = channel.wait_close();

        if !read_failed {
            if !leftover.trim().is_empty() && diagnostics.len() < 2048 { diagnostics.push_str(leftover.trim()); }
            let status = channel.exit_status().map(|s| s.to_string()).unwrap_or_else(|_| "unknown".into());
            let message = if diagnostics.trim().is_empty() {
                format!("{direction} tcpdump stopped (exit status {status})")
            } else {
                format!("{direction} tcpdump stopped (exit status {status}): {}", diagnostics.trim())
            };
            let _ = tx.send(ServerTraffic::Error(server_uuid, inbound, message));
        }

        println!("{} tcpdump finished", server_uuid);
    }


    pub fn async_run_tcpdump(self, sender: std::sync::mpsc::SyncSender<ServerTraffic>, inbound: bool) {
        let prefix = setup::get_config_prefix();
        let server_uuid = self.uuid.unwrap().clone();
        thread::spawn(move || {
            setup::set_config_prefix(prefix);

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.run_tcpdump(&sender, inbound);
            }));

            if let Err(e) = result {
                let _ = sender.send(ServerTraffic::Error(server_uuid, inbound, utilities::parse_error(e)));
            }

        });
    }

    pub(crate) fn open_session(&self, tx: Option<&Sender<ExecutionState>>) -> SshResult<Session> {
        let server_uuid = self.uuid.unwrap().clone();
        let send_channel = |msg: &str| {
            if let Some(channel) = tx {
                channel.send(ExecutionState::Message(server_uuid, msg.to_string())).ok();
            }
        };

        let ip = self.server_ip.parse()
            .map_err(|e| format!("Invalid server address: {}", e))?;
        let address = std::net::SocketAddr::new(ip, self.server_port);

        let tcp = TcpStream::connect_timeout(
            &address,
            Duration::from_secs(10)
        ).map_err(|e| format!("Connection timed out or server did not respond: {}", e))?;

        let mut session = Session::new()
            .map_err(|e| format!("Failed to create SSH session: {}", e))?;
        // Bound handshake, authentication, commands and metric reads. Capture
        // streams explicitly clear the timeout after authentication.
        session.set_timeout(10_000);
        
        send_channel("SSH session created");

        session.set_tcp_stream(tcp);
        session.handshake()
            .map_err(|e| format!("SSH handshake failed. Check the server address: {}", e))?;
        send_channel("SSH handshake completed");
        verify_known_host(&session, &self.server_ip, self.server_port, server_uuid, tx)?;
        send_channel("SSH host identity verified");

        if self.use_password {
            session.userauth_password(
                &self.ssh_user,
                &self.password,
            ).map_err(|e| format!("Password authentication failed. Check your credentials: {}", e))?;
            send_channel("Password authentication successful");
        }else{
            let passphrase = if self.use_passphrase{
                Some(self.passphrase.as_str())
            }else { None };

            let private_key_path = expand_path(&self.private_key_path);
            let public_key_path = public_key_path_for(&private_key_path);
            let public_key = public_key_path
                .as_deref()
                .filter(|path| path.exists());

            authenticate_with_private_key(
                &session,
                &self.ssh_user,
                &private_key_path,
                public_key,
                passphrase,
            ).map_err(|error| {
                private_key_auth_error(&private_key_path, public_key, passphrase.is_some(), error)
            })?;
            send_channel("SSH authentication successful");
        }

        if !session.authenticated() {
            return Err("Authentication rejected by server".to_string());
        }
        Ok(session)
    }


    fn get_metrics_avg(&self) -> Result<(f32, f32, f32, Option<u64>), MetricReadError> {
        let session = self.open_session(None)?;

        // Una sola ejecución: CPU, RAM, Discos
        let command = [CPU_METRIC_COMMAND, r#";
        free -b | awk '/Mem:/ {
            if ($2 > 0) {
                print "ram=" $3/$2;
                printf "ram_total=%.0f\n", $2;
            } else {
                print "ram=unavailable";
                print "ram_total=unavailable";
            }
        }';
        "#, ROOT_DISK_METRIC_COMMAND].concat();

        let mut channel = session.channel_session()
            .map_err(|e| format!("Unable to open metrics SSH channel: {}", e))?;
        channel.exec(&command)
            .map_err(|e| format!("Unable to start metrics command: {}", e))?;

        let mut output = String::new();
        channel.read_to_string(&mut output)
            .map_err(|e| format!("Unable to read metrics output: {}", e))?;
        let _ = channel.close();
        let _ = channel.wait_close();

        parse_metrics_output(&output)
    }


    pub fn async_get_metrics_avg(self, sender: Sender<ServerMetrics>){
        let prefix = setup::get_config_prefix();
        let server_uuid= self.uuid.unwrap().clone();
        thread::spawn(move || {
            setup::set_config_prefix(prefix);

            let sender_result= sender.clone();
            let outcome = match self.get_metrics_avg() {
                Ok((cpu, ram, disk, ram_total_bytes)) => {
                    ServerMetrics::Done(server_uuid, cpu, ram, disk, ram_total_bytes)
                },
                Err(error) => {
                    ServerMetrics::Error(server_uuid, error.message, error.ram_total_bytes)
                }
            };
            if let Err(e) = sender_result.send(outcome) {
                eprintln!("[Warning] Failed to send execution result: {}", e);
            }
        });
    }

}

#[derive(Debug)]
struct MetricReadError {
    message: String,
    ram_total_bytes: Option<u64>,
}

impl From<String> for MetricReadError {
    fn from(message: String) -> Self {
        Self { message, ram_total_bytes: None }
    }
}

// Named fields allow capacity to survive a failed CPU/disk command without
// interpreting a shifted or missing line as a different metric.
fn parse_metrics_output(output: &str) -> Result<(f32, f32, f32, Option<u64>), MetricReadError> {
    let field = |name: &str| {
        let mut matches = output.lines().filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            (key == name).then_some(value.trim())
        });
        let first = matches.next();
        if matches.next().is_some() { None } else { first }
    };
    let capacity = field("ram_total").and_then(|value| value.parse::<u64>().ok()).filter(|bytes| *bytes > 0);
    let error = |message: &str| MetricReadError { message: message.to_string(), ram_total_bytes: capacity };
    let parse_usage = |name: &str| field(name).and_then(|value| value.parse::<f32>().ok())
        .ok_or_else(|| error("Server returned invalid or incomplete metrics"));
    let cpu = parse_usage("cpu")? / 100.0;
    let ram = parse_usage("ram")?;
    let disk = parse_usage("disk")?;
    if ![cpu, ram, disk].iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)) {
        return Err(error("Server returned metrics outside the valid range"));
    }
    let round = |value: f32| (value * 100.0).round() / 100.0;
    Ok((round(cpu), round(ram), round(disk), capacity))
}

#[cfg(test)]
mod metrics_output_tests {
    use super::{parse_metrics_output, CPU_METRIC_COMMAND, ROOT_DISK_METRIC_COMMAND};

    #[cfg(unix)]
    #[test]
    fn cpu_command_uses_counter_deltas_and_rejects_bad_samples() {
        fn run_fixture(fixture: &str) -> String {
            let command = CPU_METRIC_COMMAND.replacen(
                "{ head -n 1 /proc/stat; sleep 1; head -n 1 /proc/stat; }",
                &format!("printf '%s\\n' '{fixture}'"),
                1,
            );
            let output = std::process::Command::new("sh").arg("-c").arg(command).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        }
        // guest counters are included in user/nice, and iowait counts as idle.
        assert_eq!(run_fixture("cpu 100 0 50 1000 100 20 10 0 500 0\ncpu 130 0 60 1040 110 25 15 0 800 0"), "cpu=50.000000\n");
        assert_eq!(run_fixture("cpu 100 0 50 1000\ncpu 100 0 50 1100"), "cpu=0.000000\n");
        assert_eq!(run_fixture("cpu 100 0 50 1000\ncpu 150 0 100 1000"), "cpu=100.000000\n");
        for fixture in [
            "cpu 100 0 50 1000\ncpu 100 0 50 1000", // no elapsed ticks
            "cpu 100 0 50 1000\ncpu 99 0 60 1010", // reset or wrap
            "cpu 100 0 50 1000\ncpu invalid 0 60 1010",
            "cpu 100 0 50 1000",
            "cpu0 100 0 50 1000\ncpu0 110 0 60 1010",
            "cpu 100 0 50 1000\ncpu 110 0 60 1010\ncpu 120 0 70 1020",
        ] {
            assert_eq!(run_fixture(fixture), "cpu=unavailable\n", "accepted {fixture:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn root_disk_command_accepts_overlay_and_rejects_missing_or_invalid_data() {
        fn run_df_fixture(fixture: &str) -> String {
            // Exercise the actual awk expression used over SSH with deterministic df output.
            let command = ROOT_DISK_METRIC_COMMAND.replacen(
                "LC_ALL=C df -P -k /",
                &format!("printf '%s\\n' '{fixture}'"),
                1,
            );
            let output = std::process::Command::new("sh").arg("-c").arg(command).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        }
        assert_eq!(run_df_fixture("Filesystem 1024-blocks Used Available Capacity Mounted on\noverlay 1000 350 650 35% /"), "disk=0.35\n");
        assert_eq!(run_df_fixture("Filesystem 1024-blocks Used Available Capacity Mounted on"), "disk=unavailable\n");
        assert_eq!(run_df_fixture("Filesystem 1024-blocks Used Available Capacity Mounted on\noverlay 0 0 0 0% /"), "disk=unavailable\n");
        assert_eq!(run_df_fixture("Filesystem 1024-blocks Used Available Capacity Mounted on\noverlay invalid 50 0 0% /"), "disk=unavailable\n");
    }

    #[test]
    fn parses_ram_capacity_in_bytes_without_losing_precision() {
        assert_eq!(parse_metrics_output("cpu=25\nram=0.5\nram_total=68719476736\ndisk=0.75\n").unwrap(),
            (0.25, 0.5, 0.75, Some(68_719_476_736)));
    }

    #[test]
    fn permits_unavailable_capacity_without_inventing_a_value() {
        assert_eq!(parse_metrics_output("cpu=10\nram=0.2\nram_total=unavailable\ndisk=0.3\n").unwrap().3, None);
    }

    #[test]
    fn rejects_malformed_metrics_and_capacity() {
        for output in ["cpu=10\nram=0.2\nram_total=100\n", "cpu=10\nram=NaN\nram_total=100\ndisk=0.3", "cpu=10\nram=0.2\nram_total=100\ndisk=unavailable"] {
            assert!(parse_metrics_output(output).is_err(), "accepted {output:?}");
        }
    }

    #[test]
    fn keeps_known_capacity_when_cpu_or_disk_is_unavailable() {
        for output in ["cpu=unavailable\nram=0.2\nram_total=68719476736\ndisk=0.3", "ram=0.2\nram_total=68719476736\ndisk=unavailable"] {
            assert_eq!(parse_metrics_output(output).unwrap_err().ram_total_bytes, Some(68_719_476_736));
        }
        assert_eq!(parse_metrics_output("cpu=unavailable\nram_total=0\ndisk=unavailable").unwrap_err().ram_total_bytes, None);
    }
}


fn verify_known_host(session: &Session, host: &str, port: u16, uuid: Uuid, tx: Option<&Sender<ExecutionState>>) -> SshResult<()> {
    let (key, key_type) = session.host_key().ok_or("SSH server did not present a host key")?;
    let known_path = home_dir().ok_or("Cannot locate the user's SSH known_hosts file")?.join(".ssh").join("known_hosts");
    let app_path = setup::config_path("shared/known_hosts".into());
    verify_host_key(session, host, port, uuid, tx, key, key_type, &known_path, &app_path)
}

fn verify_host_key(session: &Session, host: &str, port: u16, uuid: Uuid, tx: Option<&Sender<ExecutionState>>,
    key: &[u8], key_type: ssh2::HostKeyType, known_path: &Path, app_path: &Path) -> SshResult<()> {
    use sha2::{Digest, Sha256};
    let fingerprint = crypto::encode(&Sha256::digest(key)).trim_end_matches('=').to_string();
    let identity = format!("{host}:{port} ({key_type:?}, SHA256:{fingerprint})");
    let check = || check_host_files(session, &[known_path, app_path], host, port, key);
    match check()? {
        CheckResult::Match => return Ok(()),
        CheckResult::Mismatch => return Err(format!("SSH host key has changed for {identity}. Connection blocked; verify the key with your administrator.")),
        CheckResult::Failure => return Err(format!("Could not verify SSH host key for {identity}; connection blocked")),
        CheckResult::NotFound => {}
    }
    let tx = tx.ok_or_else(|| format!("SSH host is not trusted: {identity}. Use the server connection form or Test connection to verify it."))?;
    let (answer_tx, answer_rx) = std::sync::mpsc::channel();
    tx.send(ExecutionState::HostKeyUnknown(uuid, utilities::HostKeyPrompt {
        host: format!("{host}:{port}"), algorithm: format!("{key_type:?}"),
        fingerprint: format!("SHA256:{fingerprint}"), response: answer_tx,
    })).map_err(|_| "Cannot display SSH host verification".to_string())?;
    if !answer_rx.recv_timeout(Duration::from_secs(180)).unwrap_or(false) {
        return Err("SSH host key was not accepted; connection blocked".into());
    }
    let parent = app_path.parent().ok_or("Invalid host key store path")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create host key store: {e}"))?;
    let lock = std::fs::OpenOptions::new().write(true).create(true).open(parent.join("known_hosts.lock"))
        .map_err(|e| format!("Cannot lock host key store: {e}"))?;
    lock.try_lock().map_err(|e| format!("Host key store is busy: {e}"))?;
    match check()? {
        CheckResult::Match => return Ok(()),
        CheckResult::Mismatch => return Err("SSH host key changed while awaiting confirmation; connection blocked".into()),
        CheckResult::Failure => return Err("Cannot recheck SSH host key; connection blocked".into()),
        CheckResult::NotFound => {}
    }
    let algorithm = match key_type {
        ssh2::HostKeyType::Rsa => "ssh-rsa", ssh2::HostKeyType::Dss => "ssh-dss",
        ssh2::HostKeyType::Ecdsa256 => "ecdsa-sha2-nistp256", ssh2::HostKeyType::Ecdsa384 => "ecdsa-sha2-nistp384",
        ssh2::HostKeyType::Ecdsa521 => "ecdsa-sha2-nistp521", ssh2::HostKeyType::Ed25519 => "ssh-ed25519",
        _ => return Err("Unsupported SSH host key type; connection blocked".into()),
    };
    let mut contents = match std::fs::read_to_string(app_path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Cannot read trusted host key store: {e}")),
    };
    if !contents.is_empty() && !contents.ends_with('\n') { contents.push('\n'); }
    let token = if port == 22 { host.to_string() } else { format!("[{host}]:{port}") };
    contents.push_str(&format!("{token} {algorithm} {}\n", crypto::encode(key)));
    write_profile_atomic(app_path, &contents, false).map_err(|e| format!("Cannot save trusted host key: {e}"))?;
    Ok(())
}

fn check_host_files(session: &Session, paths: &[&Path], host: &str, port: u16, key: &[u8]) -> SshResult<CheckResult> {
    let mut matched = false;
    for path in paths {
        match std::fs::metadata(path) {
            Ok(_) => {},
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Cannot inspect {}: {e}", path.display())),
        }
        let mut hosts = session.known_hosts().map_err(|e| format!("Cannot initialize SSH host verification: {e}"))?;
        hosts.read_file(path, KnownHostFileKind::OpenSSH).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        match check_host_key(&hosts, host, port, key) {
            CheckResult::Match => matched = true,
            CheckResult::Mismatch => return Ok(CheckResult::Mismatch),
            CheckResult::Failure => return Ok(CheckResult::Failure),
            CheckResult::NotFound => {},
        }
    }
    Ok(if matched { CheckResult::Match } else { CheckResult::NotFound })
}

fn check_host_key(known_hosts: &ssh2::KnownHosts, host: &str, port: u16, key: &[u8]) -> CheckResult {
    // libssh2's check_port falls back to the unqualified host even on nonstandard
    // ports, unlike OpenSSH. Check the exact OpenSSH host token instead.
    if port == 22 { known_hosts.check(host, key) }
    else { known_hosts.check(&format!("[{host}]:{port}"), key) }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn host_verification_requires_exact_host_key_and_port() {
        let session = Session::new().unwrap();
        let mut hosts = session.known_hosts().unwrap();
        let key = b"test public host key";
        hosts.add("192.0.2.1", key, "test", ssh2::KnownHostKeyFormat::SshRsa).unwrap();
        assert!(matches!(check_host_key(&hosts, "192.0.2.1", 22, key), CheckResult::Match));
        assert!(matches!(check_host_key(&hosts, "192.0.2.1", 2222, key), CheckResult::NotFound));
        assert!(matches!(check_host_key(&hosts, "192.0.2.1", 22, b"different"), CheckResult::Mismatch));
    }

    #[test]
    fn acceptance_stores_only_the_confirmed_key_and_rejects_changes() {
        let dir = std::env::temp_dir().join(format!("worldservers-host-test-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let app_path = dir.join("known_hosts");
        let system_path = dir.join("system_known_hosts");
        let (tx, rx) = std::sync::mpsc::channel();
        let app_thread = app_path.clone();
        let system_thread = system_path.clone();
        let worker = std::thread::spawn(move || {
            verify_host_key(&Session::new().unwrap(), "192.0.2.8", 2222, Uuid::new_v4(), Some(&tx),
                b"confirmed public key", ssh2::HostKeyType::Rsa, &system_thread, &app_thread)
        });
        let prompt = match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            ExecutionState::HostKeyUnknown(_, prompt) => prompt,
            _ => panic!("expected host key prompt"),
        };
        assert_eq!(prompt.host, "192.0.2.8:2222");
        prompt.response.send(true).unwrap();
        worker.join().unwrap().unwrap();
        let session = Session::new().unwrap();
        assert!(verify_host_key(&session, "192.0.2.8", 2222, Uuid::new_v4(), None,
            b"confirmed public key", ssh2::HostKeyType::Rsa, &system_path, &app_path).is_ok());
        assert!(verify_host_key(&session, "192.0.2.8", 2222, Uuid::new_v4(), None,
            b"changed public key", ssh2::HostKeyType::Rsa, &system_path, &app_path).is_err());
        assert!(verify_host_key(&session, "192.0.2.8", 22, Uuid::new_v4(), None,
            b"confirmed public key", ssh2::HostKeyType::Rsa, &system_path, &app_path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejected_host_key_is_not_saved() {
        let dir = std::env::temp_dir().join(format!("worldservers-host-reject-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let app_path = dir.join("known_hosts");
        let worker_path = app_path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            verify_host_key(&Session::new().unwrap(), "192.0.2.9", 22, Uuid::new_v4(), Some(&tx),
                b"rejected public key", ssh2::HostKeyType::Rsa, &worker_path.with_extension("system"), &worker_path)
        });
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            ExecutionState::HostKeyUnknown(_, prompt) => prompt.response.send(false).unwrap(),
            _ => panic!("expected host key prompt"),
        }
        assert!(worker.join().unwrap().is_err());
        assert!(!app_path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn key_changed_while_waiting_for_confirmation_is_not_accepted() {
        let dir = std::env::temp_dir().join(format!("worldservers-host-race-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let app_path = dir.join("known_hosts");
        let worker_path = app_path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            verify_host_key(&Session::new().unwrap(), "192.0.2.9", 22, Uuid::new_v4(), Some(&tx),
                b"original key", ssh2::HostKeyType::Rsa, &worker_path.with_extension("system"), &worker_path)
        });
        let prompt = match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            ExecutionState::HostKeyUnknown(_, prompt) => prompt,
            _ => panic!("expected host key prompt"),
        };
        let changed = format!("192.0.2.9 ssh-rsa {}\n", crypto::encode(b"different key"));
        std::fs::write(&app_path, &changed).unwrap();
        prompt.response.send(true).unwrap();
        assert!(worker.join().unwrap().is_err());
        assert_eq!(std::fs::read_to_string(app_path).unwrap(), changed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn tcpdump_ip(value: &str) -> String {
    let value = value.trim_end_matches(':');

    if value.matches('.').count() <= 3 {
        return value.to_string();
    }

    match value.rfind('.') {
        Some(pos) => value[..pos].to_string(),
        None => value.to_string(),
    }
}


impl ValidatedServer {

    pub fn set_execution_channel(
        mut self, execution_channel: Sender<ExecutionState>
    ) -> Self{
        self.execution_channel= Some(execution_channel);
        self
    }

    pub fn save(mut self) {
        let tx = self.execution_channel
            .expect("[SystemError] No execution channel set");

        self.execution_channel= None;
        let prefix = setup::get_config_prefix();
        let profile_path = setup::config_path("servers.toml".into());
        self.server.uuid= Some(Uuid::new_v4());
        
        let server_uuid= self.server.uuid.unwrap().clone();
        thread::spawn(move || {
            setup::set_config_prefix(prefix);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.server.test_ssh_connection(tx.clone());
                self.write_to_file(tx.clone(), &profile_path).unwrap_or_else(|e| panic!("{e}"));
            }));

            let outcome = match result {
                Ok(_) => {
                    ExecutionState::Done(server_uuid)
                },
                Err(e) => {
                    ExecutionState::Error(server_uuid, utilities::parse_error(e))
                }
            };
            if let Err(e) = tx.send(outcome) {
                eprintln!("[Warning] Failed to send execution result: {}", e);
            }
        });
    }


    fn write_to_file(&self, tx: Sender<ExecutionState>, path: &Path) -> Result<(), String>
    {
        let server_uuid= self.server.uuid.unwrap().clone();
        tx.send(ExecutionState::Message(server_uuid, "Saving server to file...".to_string())).unwrap();
        let _guard = PROFILE_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut servers = read_existing_profile(path)?;
        if servers.iter().any(|server| server.server_name == self.server.server_name || server.server_ip == self.server.server_ip) {
            return Err("A server with this name or IP already exists".into());
        }
        servers.push(self.server.clone());
        write_servers(path, servers)?;
        tx.send(ExecutionState::Message(server_uuid, "Server saved successfully".to_string())).unwrap();
        Ok(())
    }

    pub fn update(mut self) {
        let tx = self.execution_channel
            .expect("[SystemError] No execution channel set");

        self.execution_channel= None;
        let prefix = setup::get_config_prefix();
        let profile_path = setup::config_path("servers.toml".into());
        let server_uuid= self.server.uuid.unwrap().clone();
        thread::spawn(move || {
            setup::set_config_prefix(prefix);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.server.test_ssh_connection(tx.clone());
                self.add_to_file(tx.clone(), &profile_path).unwrap_or_else(|e| panic!("{e}"));
            }));

            let outcome = match result {
                Ok(_) => {
                    ExecutionState::Done(server_uuid)
                },
                Err(e) => {
                    ExecutionState::Error(server_uuid, utilities::parse_error(e))
                }
            };
            if let Err(e) = tx.send(outcome) {
                eprintln!("[Warning] Failed to send execution result: {}", e);
            }
        });
    }


    fn add_to_file(&self, tx: Sender<ExecutionState>, path: &Path) -> Result<(), String>
    {
        let server_uuid= self.server.uuid.unwrap().clone();
        tx.send(ExecutionState::Message(server_uuid, "Saving server to file...".to_string())).unwrap();
        let _guard = PROFILE_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut servers = read_existing_profile(path)?;
        if let Some(pos) = servers.iter().position(|s| s.uuid == self.server.uuid) {
            servers[pos] = self.server.clone();
            tx.send(ExecutionState::Message(server_uuid, "Server updated successfully".to_string())).unwrap();
        } else { return Err("Server no longer exists in the profile".into()); }
        write_servers(path, servers)?;
        tx.send(ExecutionState::Message(server_uuid, "Server saved successfully".to_string())).unwrap();
        Ok(())
    }

    
}



pub(crate) fn expand_path(key_path: &str) -> std::path::PathBuf {
    let key_path = key_path.trim().trim_matches(['"', '\'']);

    if let Some(rest) = key_path.strip_prefix('~') {
        if let Some(home) = home_dir() {
            let mut path = home;
            let rest = rest.trim_start_matches(['/', '\\']);

            if !rest.is_empty() {
                path.push(rest);
            }

            return path;
        }
    }

    std::path::PathBuf::from(key_path)
}

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .or_else(|| {
            let drive = std::env::var_os("HOMEDRIVE")?;
            let path = std::env::var_os("HOMEPATH")?;
            let mut home = std::ffi::OsString::from(drive);
            home.push(path);
            Some(home)
        })
        .map(std::path::PathBuf::from)
}

fn public_key_path_for(private_key_path: &std::path::Path) -> Option<std::path::PathBuf> {
    let file_name = private_key_path.file_name()?;
    let mut public_file_name = file_name.to_os_string();
    public_file_name.push(".pub");
    Some(private_key_path.with_file_name(public_file_name))
}

fn authenticate_with_private_key(
    session: &Session,
    username: &str,
    private_key_path: &Path,
    public_key_path: Option<&Path>,
    passphrase: Option<&str>,
) -> Result<(), ssh2::Error> {
    session.userauth_pubkey_file(
        username,
        public_key_path,
        private_key_path,
        passphrase,
    )
}

fn private_key_auth_error(
    private_key_path: &Path,
    public_key_path: Option<&Path>,
    passphrase_enabled: bool,
    error: ssh2::Error,
) -> String {
    let mut details = vec![
        format!("SSH authentication failed for key: {}", private_key_path.display()),
        format!("libssh2 error: {}", error),
        format!(
            "public key file: {}",
            public_key_path
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not found next to private key".to_string())
        ),
        format!(
            "passphrase: {}",
            if passphrase_enabled { "enabled" } else { "disabled" }
        ),
    ];

    if let Some(hint) = private_key_format_hint(private_key_path) {
        details.push(hint);
    }

    details.join("\n")
}

fn private_key_format_hint(private_key_path: &Path) -> Option<String> {
    let first_line = std::fs::read_to_string(private_key_path)
        .ok()?
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    match first_line.as_str() {
        "-----BEGIN OPENSSH PRIVATE KEY-----" => Some(
            "key format: OpenSSH. If this keeps failing on Windows, convert a copy to PEM with `ssh-keygen -p -m PEM -f <key_path>` or create a PEM RSA key.".to_string()
        ),
        "-----BEGIN RSA PRIVATE KEY-----"
        | "-----BEGIN EC PRIVATE KEY-----"
        | "-----BEGIN DSA PRIVATE KEY-----" => Some("key format: PEM".to_string()),
        line if line.starts_with("PuTTY-User-Key-File-") => Some(
            "key format: PuTTY PPK. Export it as an OpenSSH/PEM private key before using it here.".to_string()
        ),
        "" => Some("key format: private key file appears empty or unreadable".to_string()),
        _ => Some(format!("key format: unrecognized first line `{}`", first_line)),
    }
}

#[cfg(test)]
mod network_command_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn noninteractive_network_commands_include_administration_paths() {
        let output = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(network_command("printf '%s' \"$PATH\""))
            .env("PATH", "/custom/bin:/usr/bin")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "/custom/bin:/usr/bin:/usr/sbin:/sbin:/usr/bin:/bin");
        let output = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(network_command("printf '%s' \"$PATH\""))
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "/usr/sbin:/sbin:/usr/bin:/bin");
    }

}
