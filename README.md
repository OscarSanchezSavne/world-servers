# WorldServers

**Real-time monitoring of remote servers in a 3D world.**

WorldServers is a desktop application (Rust + Bevy 3D) that visualizes remote Debian/Ubuntu servers as 3D objects with real-time CPU, RAM, disk and network traffic metrics. The application collects metrics and captures network traffic over SSH.

> Open source · developed by **https://savne.net**

---

## Features

- **Server registration** via SSH with support for private keys (with or without passphrase) or password.
- **Interactive 3D world** with procedural hexagonal platforms and separate CPU, memory and disk models. The number of memory modules reflects the reported total RAM; peers with unknown capacity keep a neutral appearance.
- **Visual monitoring**: the flower indicates capture startup, active capture or errors, while floating labels show CPU, RAM and root filesystem usage. Grey readings indicate the last metrics could not be refreshed.
- **Real-time network traffic capture**: inbound and outbound packets between servers, with lines showing each connection.
- **Profile transfer** from the welcome screen: export a portable `.toml.gz` archive and import it as a new profile.
- **SSH console**: open a line-based SSH console inside the application from a registered server's details. Full-screen terminal applications are not supported.
- **External IP lookup**: optionally display public network-registration information from RIPEstat for peers without a manual alias. This sends those public IPs to RIPEstat and requires the `curl` command.

---

## Getting Started

### Requirements

- Target servers must be **Debian/Ubuntu** with `tcpdump` (`sudo apt install tcpdump`).
- SSH accessible from the machine running the app.

---

## Security

- SSH authentication uses a private key or password.
- Before authenticating, the application checks the server's host key against the user's SSH `known_hosts` and WorldServers' shared host key store. For a new server, compare its fingerprint with a trusted source and explicitly accept it in the connection dialog. A changed host key blocks the connection until investigated.
- Profile files are obfuscated using a machine-derived key, **not encrypted**. Passwords and passphrases stored in profiles can be recovered; protect the configuration directory and prefer SSH keys without stored passphrases where appropriate.
- Exported archives omit passwords and passphrases by default. If you choose to include them, they are readable in the archive. Private key files are never exported; check their paths on the destination machine.
- The SSH console uses the application's host-key verification. It masks input by default; the remote shell controls whether submitted input is echoed.

---

## Tests

```bash
cd desktop-app
cargo test
cargo test -- --nocapture
```

---

## Building the AppImage (Linux)

The AppImage is generated inside a **Debian 12 container** to guarantee compatibility with glibc on Debian 12 systems and later.

### 1. Prepare the build container

```bash
cd .devops
docker compose up --build
docker compose run --rm build bash
```

### 2. Inside the container

```bash
# Build release in Debian 12
cd desktop-app
cargo build --release
cd ..

# Copy the binary to the AppDir
cp desktop-app/target/release/desktop-app desktop-app/AppDir/usr/bin/worldservers

# Set the output and clean libraries so they regenerate from Debian 12
export OUTPUT=/app/desktop-app/AppDir/WorldServers-x86_64.deb12.AppImage
export ARCH=x86_64
export APPIMAGE_EXTRACT_AND_RUN=1

rm -rf desktop-app/AppDir/usr/lib/*

# Generate the AppImage with linuxdeploy
rm /app/desktop-app/AppDir/WorldServers-x86_64.deb12.AppImage
linuxdeploy --appdir desktop-app/AppDir \
  --executable desktop-app/AppDir/usr/bin/worldservers \
  --desktop-file desktop-app/AppDir/usr/share/applications/worldservers.desktop \
  --icon-file desktop-app/AppDir/usr/share/icons/hicolor/256x256/apps/worldservers.png \
  --output appimage
```

The resulting AppImage is placed at `desktop-app/AppDir/WorldServers-x86_64.deb12.AppImage`.

---

## Building the Windows Portable App

The Windows build is exported to `desktop-app/AppDirWindows`.

```powershell
cd desktop-app
cargo build --release

# Recreate the Windows portable directory
Remove-Item AppDirWindows -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force AppDirWindows

# Copy the executable and runtime assets
Copy-Item target\release\desktop-app.exe AppDirWindows\WorldServers.exe
Copy-Item AppDir\usr\share\worldservers\assets AppDirWindows\assets -Recurse
```

Run the app from:

```powershell
AppDirWindows\WorldServers.exe
```

---

## Persistence

- On Linux, configuration is stored in `.config` relative to the working directory. Profiles use legacy obfuscation, not encryption.
- On Windows, configuration is stored in `%APPDATA%\WorldServers` (or `%USERPROFILE%\AppData\Roaming\WorldServers` if `APPDATA` is unavailable). New and updated profiles use Windows DPAPI, tied to the current user account and computer. A legacy `.config` in the starting working directory is copied without overwriting existing files; the originals are retained. Older profiles in other locations must be moved or exported manually.
- `servers.toml` is the default profile. `shared/known_hosts` stores SSH host keys explicitly trusted in WorldServers, shared across profiles.
- To transfer a profile between computers, export and import a compressed profile. Private SSH key files are not included, and their paths may need to be updated. Passwords and passphrases are excluded by default; an export that includes them is not encrypted.

---

## License

Open source project under the MIT license. See the [LICENSE](../LICENSE) file.
