use std::{collections::BTreeMap, path::{Path, PathBuf}};

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

pub const DIRECTORY_FILE: &str = "ip-aliases.toml";

#[derive(Default, Serialize, Deserialize)]
struct DirectoryFile {
    aliases: BTreeMap<String, String>,
}

#[derive(Resource)]
pub struct IpDirectory {
    path: PathBuf,
    aliases: BTreeMap<String, String>,
    pub load_error: Option<String>,
}

impl Default for IpDirectory {
    fn default() -> Self {
        Self::load(crate::core::system::setup::config_path("".into()).join("shared").join(DIRECTORY_FILE))
    }
}

impl IpDirectory {
    fn load(path: PathBuf) -> Self {
        let loaded = match std::fs::read_to_string(&path) {
            Ok(content) => toml::from_str::<DirectoryFile>(&content)
                .map_err(|e| format!("Cannot read IP directory: {e}")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(DirectoryFile::default()),
            Err(error) => Err(format!("Cannot read IP directory: {error}")),
        };
        match loaded {
            Ok(file) => Self { path, aliases: file.aliases, load_error: None },
            Err(error) => Self { path, aliases: BTreeMap::new(), load_error: Some(error) },
        }
    }

    pub fn alias(&self, ip: &str) -> Option<&str> {
        self.aliases.get(ip).map(String::as_str)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.aliases.iter().map(|(ip, alias)| (ip.as_str(), alias.as_str()))
    }

    pub fn set_alias(&mut self, ip: &str, alias: &str) -> Result<(), String> {
        if let Some(error) = &self.load_error { return Err(error.clone()); }
        if ip.parse::<std::net::IpAddr>().is_err() { return Err("Invalid IP address".into()); }
        let mut aliases = self.aliases.clone();
        let alias = alias.trim();
        if alias.is_empty() { aliases.remove(ip); } else { aliases.insert(ip.to_string(), alias.to_string()); }
        let content = toml::to_string(&DirectoryFile { aliases: aliases.clone() }).map_err(|e| e.to_string())?;
        write_atomic(&self.path, &content)?;
        self.aliases = aliases;
        Ok(())
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let parent = path.parent().ok_or("Invalid directory path")?;
    std::fs::create_dir_all(parent).map_err(|error| format!("Cannot create IP directory folder: {error}"))?;
    let temp = parent.join(format!(".ip-aliases-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        file.write_all(content.as_bytes())?;
        drop(file);
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temp); }
    result.map_err(|error| format!("Cannot save IP directory: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_survive_reload_and_can_be_removed() {
        let path = std::env::temp_dir().join(format!("worldservers-aliases-{}.toml", uuid::Uuid::new_v4()));
        let mut directory = IpDirectory::load(path.clone());
        directory.set_alias("192.0.2.5", "  CDN  ").unwrap();
        let mut reloaded = IpDirectory::load(path.clone());
        assert_eq!(reloaded.alias("192.0.2.5"), Some("CDN"));
        reloaded.set_alias("192.0.2.5", "").unwrap();
        assert_eq!(IpDirectory::load(path.clone()).alias("192.0.2.5"), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_directory_is_never_overwritten() {
        let path = std::env::temp_dir().join(format!("worldservers-aliases-{}.toml", uuid::Uuid::new_v4()));
        std::fs::write(&path, "invalid = [").unwrap();
        let mut directory = IpDirectory::load(path.clone());
        assert!(directory.set_alias("192.0.2.5", "CDN").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "invalid = [");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn changing_alias_updates_external_server_and_its_scene_label() {
        use bevy::prelude::*;
        use bevy_fontmesh::TextMesh;
        use crate::visualizer::{component::{server::Server, servers::Servers}, entity::server_entity::ServerNameLabel, system::server_system::refresh_external_aliases};

        let path = std::env::temp_dir().join(format!("worldservers-aliases-{}.toml", uuid::Uuid::new_v4()));
        let mut directory = IpDirectory::load(path.clone());
        directory.set_alias("192.0.2.5", "CDN").unwrap();
        let server = Server {
            ip: "192.0.2.5".into(), name: "192.0.2.5".into(), external: true,
            uuid: None, entity: None, entity_cell: None, entity_disk_load: None,
            entity_cpu_load: None, entity_ram_load: None, position: Vec3::ZERO, visible: true,
        };
        let mut app = App::new();
        app.insert_resource(directory);
        let root = app.world_mut().spawn(server.clone()).id();
        let label = app.world_mut().spawn((ServerNameLabel, TextMesh { text: server.name.clone(), ..default() }, Transform::default())).id();
        app.world_mut().entity_mut(root).add_child(label);
        let list = app.world_mut().spawn(Servers { list: vec![server], list_original_servers: vec![], ..Default::default() }).id();
        app.add_systems(Update, refresh_external_aliases);
        app.update();
        assert_eq!(app.world().get::<Server>(root).unwrap().name, "CDN");
        assert_eq!(app.world().get::<Servers>(list).unwrap().list[0].name, "CDN");
        assert_eq!(app.world().get::<TextMesh>(label).unwrap().text, "CDN");
        app.world_mut().resource_mut::<IpDirectory>().set_alias("192.0.2.5", "").unwrap();
        app.update();
        assert_eq!(app.world().get::<Server>(root).unwrap().name, "192.0.2.5");
        assert_eq!(app.world().get::<TextMesh>(label).unwrap().text, "192.0.2.5");
        std::fs::remove_file(path).unwrap();
    }
}
