use std::sync::{OnceLock, RwLock};
use std::{cell::RefCell, path::PathBuf};

static ACTIVE_PROFILE: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

pub fn set_active_profile(path: Option<PathBuf>) {
    *ACTIVE_PROFILE
        .get_or_init(|| RwLock::new(None))
        .write()
        .unwrap() = path;
}

pub fn active_profile() -> Option<PathBuf> {
    ACTIVE_PROFILE
        .get_or_init(|| RwLock::new(None))
        .read()
        .unwrap()
        .clone()
}

// Se maneja la variable de entorno por sesión/hilo
// Tener en cuenta, en el ui se tiene un hilo principal
// al abrir un subhilo no se hereda el entorno, pero ,
// en producción no importa ya que ese hilo es None
thread_local! {
    static CONFIG_PREFIX: RefCell<String> = RefCell::new(String::new());
}

pub fn init_config(environment: Option<String>) {
    let prefix = environment.map(|p| format!("_{}", p)).unwrap_or_default();

    self::set_config_prefix(prefix.clone());

    let path = config_directory(&prefix);

    #[cfg(windows)]
    if prefix.is_empty() {
        // Releases before the Windows data directory was introduced used the
        // working directory. Leave it untouched and copy its contents once.
        if let Err(error) = migrate_legacy_config(&PathBuf::from(".config"), &path) {
            panic!("Could not migrate the existing .config directory to {}: {error}. The original files were not removed.", path.display());
        }
    }

    if !PathBuf::from(&path).exists() {
        std::fs::create_dir_all(&path).expect("Failed to create .config directory");
    }
}

pub fn config_path(file: String) -> PathBuf {
    let prefix = self::get_config_prefix();
    if prefix.is_empty() && file == "servers.toml" {
        if let Some(path) = active_profile() {
            return path;
        }
    }
    config_directory(&prefix).join(file)
}

fn config_directory(prefix: &str) -> PathBuf {
    // Named configurations are used by tests and must stay isolated from the
    // real user profile on every platform.
    if !prefix.is_empty() {
        return PathBuf::from(format!(".config{prefix}"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            return PathBuf::from(appdata).join("WorldServers");
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()) {
            return PathBuf::from(profile)
                .join("AppData")
                .join("Roaming")
                .join("WorldServers");
        }
        eprintln!(
            "APPDATA and USERPROFILE are unavailable; using .config in the current directory"
        );
    }
    PathBuf::from(".config")
}

#[cfg(any(windows, test))]
fn migrate_legacy_config(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    const MARKER: &str = ".legacy-config-migrated";
    if !source.is_dir() || destination.join(MARKER).exists() || source == destination {
        return Ok(());
    }
    copy_missing_files(source, destination)?;
    std::fs::write(
        destination.join(MARKER),
        b"Legacy configuration copied; original files were retained.\n",
    )
}

#[cfg(any(windows, test))]
fn copy_missing_files(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> std::io::Result<()> {
    use std::io;
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_missing_files(&entry.path(), &target)?;
        } else if file_type.is_file()
            || (file_type.is_symlink() && std::fs::metadata(entry.path())?.is_file())
        {
            // Never replace data already present in the new location.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
            {
                Ok(mut output) => {
                    if let Err(error) = (|| -> io::Result<()> {
                        io::copy(&mut std::fs::File::open(entry.path())?, &mut output)?;
                        Ok(())
                    })() {
                        drop(output);
                        let _ = std::fs::remove_file(&target);
                        return Err(error);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        } else if file_type.is_symlink() {
            // Avoid traversing directory links (which can contain cycles), but
            // do not report success while silently omitting their contents.
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "legacy configuration contains a directory link: {}",
                    entry.path().display()
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn clean_config() {
    let path = self::config_path("".into());
    if PathBuf::from(&path).exists() {
        std::fs::remove_dir_all(&path).expect("Failed to remove config directory");
    }
}

pub fn get_config_prefix() -> String {
    CONFIG_PREFIX.with(|cell| cell.borrow().clone())
}

pub fn set_config_prefix(prefix: String) {
    CONFIG_PREFIX.with(|cell| {
        *cell.borrow_mut() = prefix;
    });
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_profiles_are_copied_once_without_overwriting_or_deleting() {
        let root =
            std::env::temp_dir().join(format!("worldservers-config-{}", uuid::Uuid::new_v4()));
        let legacy = root.join("legacy");
        let target = root.join("appdata");
        fs::create_dir_all(legacy.join("shared")).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(legacy.join("servers.toml"), b"legacy").unwrap();
        fs::write(legacy.join("shared/known_hosts"), b"hosts").unwrap();
        fs::write(legacy.join("other.toml"), b"old").unwrap();
        fs::write(target.join("other.toml"), b"new").unwrap();

        migrate_legacy_config(&legacy, &target).unwrap();
        assert_eq!(fs::read(target.join("servers.toml")).unwrap(), b"legacy");
        assert_eq!(
            fs::read(target.join("shared/known_hosts")).unwrap(),
            b"hosts"
        );
        assert_eq!(fs::read(target.join("other.toml")).unwrap(), b"new");
        assert_eq!(fs::read(legacy.join("servers.toml")).unwrap(), b"legacy");

        // Deleting a migrated profile must not restore it at the next launch.
        fs::remove_file(target.join("servers.toml")).unwrap();
        migrate_legacy_config(&legacy, &target).unwrap();
        assert!(!target.join("servers.toml").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_legacy_directory_does_not_mark_migration_complete() {
        let root =
            std::env::temp_dir().join(format!("worldservers-config-{}", uuid::Uuid::new_v4()));
        let legacy = root.join("legacy");
        let target = root.join("appdata");
        migrate_legacy_config(&legacy, &target).unwrap();
        assert!(!target.exists());
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("servers.toml"), b"legacy").unwrap();
        migrate_legacy_config(&legacy, &target).unwrap();
        assert_eq!(fs::read(target.join("servers.toml")).unwrap(), b"legacy");
        fs::remove_dir_all(root).unwrap();
    }
}
