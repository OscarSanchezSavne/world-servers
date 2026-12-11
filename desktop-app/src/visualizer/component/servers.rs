use bevy::{ecs::component::Component, math::Vec3};
use uuid::Uuid;

use crate::{core, visualizer};

#[derive(Component, Debug, Default)]
pub struct Servers{
    pub list: Vec<visualizer::component::server::Server>,
    pub list_original_servers: Vec<core::server::manager::Server>,
    pub preferred_positions: std::collections::HashMap<String, Vec3>,
}


impl Servers {
    pub fn empty() -> Self {
        Self::default()
    }
    
    pub fn create() -> Self {
        let list_original_servers= core::server::manager::Server::get_servers();
        let mut bevy_servers= Vec::new();
        for server in list_original_servers.iter() {
            bevy_servers.push(visualizer::component::server::Server{
                ip: server.server_ip.clone(),
                name: server.server_name.clone(),
                external: false,
                uuid: server.uuid.clone(),
                entity: None,
                entity_cell: None,
                position: Vec3::ZERO,
                visible: true,
                entity_disk_load: None,
                entity_cpu_load: None,
                entity_ram_load: None,
            });
        }
        Self { 
            list: bevy_servers,
            list_original_servers,
            preferred_positions: Default::default(),
        }
    }

    /// Apply additions without replacing scene entities or the existing SSH sessions.
    /// Edits and removals require a full reload because their capture workers
    /// currently cannot be stopped independently.
    pub fn add_registered_servers(&mut self, updated: &[core::server::manager::Server]) -> bool {
        let previous = &self.list_original_servers;
        if updated.len() <= previous.len() { return false; }

        let mut ids = std::collections::HashSet::new();
        let mut ips = std::collections::HashSet::new();
        if updated.iter().any(|server| {
            server.uuid.is_none() || !ids.insert(server.uuid) || !ips.insert(&server.server_ip)
        }) { return false; }
        if previous.iter().any(|old| !updated.iter().any(|new| new.uuid == old.uuid && new == old)) {
            return false;
        }

        let additions: Vec<_> = updated.iter().filter(|new| {
            !previous.iter().any(|old| old.uuid == new.uuid)
        }).collect();
        if additions.iter().any(|new| self.list.iter().any(|server| {
            !server.external && (server.uuid == new.uuid || server.ip == new.server_ip)
        })) { return false; }

        for server in additions {
            self.list.push(visualizer::component::server::Server {
                ip: server.server_ip.clone(),
                name: server.server_name.clone(),
                external: false,
                uuid: server.uuid,
                entity: None,
                entity_cell: None,
                position: Vec3::ZERO,
                visible: true,
                entity_disk_load: None,
                entity_cpu_load: None,
                entity_ram_load: None,
            });
        }
        self.list_original_servers = updated.to_vec();
        true
    }
    
    pub fn add_external_server(
        &mut self, ip: String, name: String, near: Vec3
    ){
        if self.list.iter().any(|server| server.ip == ip) {
            return;
        }
        self.preferred_positions.insert(ip.clone(), near);
        self.list.push(visualizer::component::server::Server{
            ip: ip,
            name: name,
            external: true,
            uuid: Some(Uuid::new_v4()),
            entity: None,
            entity_cell: None,
            position: Vec3::ZERO,
            visible: true,
                entity_disk_load: None,
                entity_cpu_load: None,
                entity_ram_load: None,
        });
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Entity;

    fn registered(name: &str, ip: &str) -> core::server::manager::Server {
        core::server::manager::Server {
            uuid: Some(Uuid::new_v4()), server_name: name.into(), server_ip: ip.into(),
            server_port: 22, ssh_user: "admin".into(), ..Default::default()
        }
    }

    #[test]
    fn adding_a_server_keeps_existing_scene_identity_and_external_peers() {
        let original = registered("first", "192.0.2.1");
        let added = registered("second", "192.0.2.2");
        let old_entity = Entity::from_raw_u32(5).unwrap();
        let mut list = Servers::empty();
        list.list_original_servers.push(original.clone());
        list.list.push(visualizer::component::server::Server {
            ip: original.server_ip.clone(), name: original.server_name.clone(), external: false,
            uuid: original.uuid, entity: Some(old_entity), entity_cell: None,
            position: Vec3::new(10.0, 20.0, 3.0), visible: false,
            entity_disk_load: None, entity_cpu_load: None, entity_ram_load: None,
        });
        list.add_external_server("192.0.2.3".into(), "peer".into(), Vec3::ZERO);

        assert!(list.add_registered_servers(&[original.clone(), added.clone()]));
        assert_eq!(list.list_original_servers, vec![original, added.clone()]);
        assert_eq!(list.list.len(), 3);
        assert_eq!(list.list[0].entity, Some(old_entity));
        assert_eq!(list.list[0].position, Vec3::new(10.0, 20.0, 3.0));
        assert!(!list.list[0].visible);
        assert!(list.list[1].external);
        assert_eq!(list.list[2].uuid, added.uuid);
        assert!(list.list[2].entity.is_none());
        assert!(!list.list[2].external);
    }

    #[test]
    fn edits_removals_and_duplicate_identifiers_are_not_treated_as_additions() {
        let original = registered("first", "192.0.2.1");
        let added = registered("second", "192.0.2.2");
        let mut list = Servers { list_original_servers: vec![original.clone()], ..Default::default() };
        let mut edited = original.clone();
        edited.server_name = "changed".into();
        assert!(!list.add_registered_servers(&[edited, added.clone()]));
        assert!(!list.add_registered_servers(&[]));
        let mut duplicate = added;
        duplicate.uuid = original.uuid;
        assert!(!list.add_registered_servers(&[original.clone(), duplicate]));
        assert_eq!(list.list_original_servers, vec![original]);
        assert!(list.list.is_empty());
    }
}
