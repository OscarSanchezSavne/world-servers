use bevy::{prelude::*};

use crate::visualizer;
use std::{collections::HashSet, time::Duration};

const EXTERNAL_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

// Retained as a resource for lifecycle compatibility; activity itself is shared
// with the capture sender in PackageDataQueue.
#[derive(Resource, Default)]
pub struct ExternalActivity;

/// Remove a discovered peer when the same address becomes a registered server.
/// The registered server is spawned separately by `server_system::create`.
pub fn remove_registered_external_servers(
    mut commands: Commands,
    mut servers: Query<&mut visualizer::component::servers::Servers>,
    mut grid: Query<&mut visualizer::component::grid::Grid>,
    server_cells: Query<&visualizer::component::cell::Cell, With<visualizer::component::server::Server>>,
) {
    let Ok(mut servers) = servers.single_mut() else { return; };
    let registered: HashSet<String> = servers.list.iter().filter(|server| !server.external)
        .map(|server| server.ip.clone()).collect();
    if !servers.list.iter().any(|server| server.external && registered.contains(&server.ip)) { return; }
    let Ok(mut grid) = grid.single_mut() else { return; };
    for server in servers.list.iter().filter(|server| server.external && registered.contains(&server.ip)) {
        if let Some(entity) = server.entity {
            if let Ok(cell) = server_cells.get(entity) {
                if let Some(cell_entity) = grid.release_cell(cell.uuid) {
                    commands.entity(cell_entity).despawn();
                }
            }
            commands.entity(entity).despawn();
        }
    }
    servers.list.retain(|server| !server.external || !registered.contains(&server.ip));
    servers.preferred_positions.retain(|ip, _| !registered.contains(ip));
}

pub fn listen(
    mut package_data_queue: ResMut<visualizer::resource::package_data_queue::PackageDataQueue>,
    servers: Query<&visualizer::component::servers::Servers>,
) {
    let Ok(servers) = servers.single() else { return; };
    const MAX_PACKAGES_PER_FRAME: usize = 200;
    let mut received = Vec::new();
    {
        let rx = package_data_queue.rx.lock().unwrap();
        for _ in 0..MAX_PACKAGES_PER_FRAME {
            let Ok(package) = rx.try_recv() else { break; };
            received.push(package);
        }
    }
    for mut package in received {
        if classify_package(&mut package.package_data, &servers) {
            package_data_queue.add(package);
        }
    }
}

/// Classify against the current registered servers and retain only the
/// outbound copy of internal traffic, which both endpoints can capture.
fn classify_package(packet: &mut crate::ui::utilities::TcpdumpPacket, servers: &visualizer::component::servers::Servers) -> bool {
    let internal = servers.list.iter().any(|server| !server.external && server.ip == packet.src_ip)
        && servers.list.iter().any(|server| !server.external && server.ip == packet.dst_ip);
    packet.internal = Some(internal);
    !(internal && packet.inbound)
}

pub fn remove_inactive_external_servers(
    mut commands: Commands,
    package_data_queue: Res<visualizer::resource::package_data_queue::PackageDataQueue>,
    mut servers: Query<&mut visualizer::component::servers::Servers>,
    mut grid: Query<&mut visualizer::component::grid::Grid>,
    server_cells: Query<&visualizer::component::cell::Cell, With<visualizer::component::server::Server>>,
) {
    let Ok(mut servers) = servers.single_mut() else { return; };
    let Ok(mut grid) = grid.single_mut() else { return; };
    let existing: HashSet<_> = servers.list.iter().filter(|server| server.external)
        .map(|server| server.ip.as_str()).collect();
    let expired = package_data_queue.expire_external(&existing, EXTERNAL_IDLE_TIMEOUT);
    if expired.is_empty() { return; }
    for server in servers.list.iter().filter(|server| server.external && expired.contains(&server.ip)) {
        if let Some(entity) = server.entity {
            if let Ok(cell) = server_cells.get(entity) {
                if let Some(cell_entity) = grid.release_cell(cell.uuid) {
                    commands.entity(cell_entity).despawn();
                }
            }
            commands.entity(entity).despawn();
        }
    }
    servers.list.retain(|server| !server.external || !expired.contains(&server.ip));
    servers.preferred_positions.retain(|ip, _| !expired.contains(ip));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_registered_server_reclassifies_traffic_without_restarting_capture() {
        use visualizer::component::{package_data::RawPackage, server::Server, servers::Servers};
        use visualizer::resource::package_data_queue::PackageDataQueue;
        use crate::ui::utilities::TcpdumpPacket;
        use uuid::Uuid;

        let make_server = |ip: &str| Server {
            ip: ip.into(), name: ip.into(), external: false, uuid: Some(Uuid::new_v4()),
            entity: None, entity_cell: None, entity_disk_load: None, entity_cpu_load: None,
            entity_ram_load: None, position: Vec3::ZERO, visible: true,
        };
        let mut app = App::new();
        app.insert_resource(PackageDataQueue::default()).add_systems(Update, listen);
        let list = app.world_mut().spawn(Servers {
            list: vec![make_server("192.0.2.1")], ..Default::default()
        }).id();
        let packet = |inbound| RawPackage { server_uuid: Uuid::new_v4(), package_data: TcpdumpPacket {
            src_ip: "192.0.2.1".into(), dst_ip: "192.0.2.2".into(),
            size: 100, inbound, internal: None,
        }};

        app.world().resource::<PackageDataQueue>().tx.send(packet(false)).unwrap();
        app.update();
        assert_eq!(app.world_mut().resource_mut::<PackageDataQueue>().take()[0].package_data.internal, Some(false));

        app.world_mut().get_mut::<Servers>(list).unwrap().list.push(make_server("192.0.2.2"));
        let queue = app.world().resource::<PackageDataQueue>();
        queue.tx.send(packet(false)).unwrap();
        queue.tx.send(packet(true)).unwrap();
        app.update();
        let received = app.world_mut().resource_mut::<PackageDataQueue>().take();
        assert_eq!(received.len(), 1, "only the outbound copy is rendered");
        assert_eq!(received[0].package_data.internal, Some(true));
        assert!(!received[0].package_data.inbound);
    }

    #[test]
    fn expiration_removes_only_external_server_and_releases_its_cell() {
        use visualizer::component::{cell::Cell, grid::Grid, server::Server, servers::Servers};
        use visualizer::resource::package_data_queue::PackageDataQueue;
        use uuid::Uuid;

        let mut app = App::new();
        let queue = PackageDataQueue::default();
        assert!(queue.watch_external("192.0.2.1"));
        queue.age_external_for_test("192.0.2.1", Duration::from_secs(301));
        app.insert_resource(queue);
        let cell_entity = app.world_mut().spawn_empty().id();
        let cell = Cell { position: Vec3::ZERO, asigned: true, uuid: Uuid::new_v4(), entity: Some(cell_entity) };
        let make_server = |ip: &str, external| Server {
            ip: ip.into(), name: ip.into(), external, uuid: Some(Uuid::new_v4()),
            entity: None, entity_cell: None, entity_disk_load: None, entity_cpu_load: None,
            entity_ram_load: None, position: Vec3::ZERO, visible: false,
        };
        let mut external = make_server("192.0.2.1", true);
        let entity = app.world_mut().spawn((external.clone(), cell.clone())).id();
        external.entity = Some(entity);
        let internal = make_server("192.0.2.2", false);
        let list_entity = app.world_mut().spawn(Servers { list: vec![external, internal], list_original_servers: vec![], ..Default::default() }).id();
        let grid_entity = app.world_mut().spawn(Grid {
            cols: 1, rows: 1, matrix_cells: vec![vec![cell]], expanded: false, positions: vec![],
        }).id();
        app.add_systems(Update, remove_inactive_external_servers);
        app.update();
        let list = app.world().get::<Servers>(list_entity).unwrap();
        assert_eq!(list.list.len(), 1);
        assert!(!list.list[0].external);
        let grid = app.world().get::<Grid>(grid_entity).unwrap();
        assert!(!grid.matrix_cells[0][0].asigned);
        assert!(grid.matrix_cells[0][0].entity.is_none());
        assert_eq!(grid.positions, vec![(0, 0)]);
        assert!(app.world().get_entity(entity).is_err());
        assert!(app.world().get_entity(cell_entity).is_err());
    }
}


#[cfg(test)]
mod registration_tests {
    use super::*;
    use visualizer::component::{cell::Cell, grid::Grid, server::Server, servers::Servers};
    use uuid::Uuid;

    #[test]
    fn registering_discovered_peer_removes_only_external_node_and_releases_cell() {
        let mut app = App::new();
        let cell_entity = app.world_mut().spawn_empty().id();
        let cell = Cell { position: Vec3::ZERO, asigned: true, uuid: Uuid::new_v4(), entity: Some(cell_entity) };
        let make_server = |ip: &str, external| Server {
            ip: ip.into(), name: ip.into(), external, uuid: Some(Uuid::new_v4()),
            entity: None, entity_cell: None, entity_disk_load: None, entity_cpu_load: None,
            entity_ram_load: None, position: Vec3::ZERO, visible: true,
        };
        let mut discovered = make_server("192.0.2.1", true);
        let discovered_entity = app.world_mut().spawn((discovered.clone(), cell.clone())).id();
        discovered.entity = Some(discovered_entity);
        let registered = make_server("192.0.2.1", false);
        let unrelated = make_server("192.0.2.2", true);
        let unrelated_entity = app.world_mut().spawn(unrelated.clone()).id();
        let mut unrelated = unrelated;
        unrelated.entity = Some(unrelated_entity);
        let list_entity = app.world_mut().spawn(Servers {
            list: vec![discovered, unrelated, registered],
            preferred_positions: [("192.0.2.1".into(), Vec3::ZERO), ("192.0.2.2".into(), Vec3::ONE)].into(),
            ..Default::default()
        }).id();
        let grid_entity = app.world_mut().spawn(Grid {
            cols: 1, rows: 1, matrix_cells: vec![vec![cell]], expanded: false, positions: vec![],
        }).id();
        app.add_systems(Update, remove_registered_external_servers);
        app.update();

        let list = app.world().get::<Servers>(list_entity).unwrap();
        assert_eq!(list.list.len(), 2);
        assert!(list.list.iter().any(|server| !server.external && server.ip == "192.0.2.1"));
        assert!(list.list.iter().any(|server| server.external && server.ip == "192.0.2.2"));
        assert!(!list.preferred_positions.contains_key("192.0.2.1"));
        assert!(list.preferred_positions.contains_key("192.0.2.2"));
        let grid = app.world().get::<Grid>(grid_entity).unwrap();
        assert!(!grid.matrix_cells[0][0].asigned);
        assert!(grid.matrix_cells[0][0].entity.is_none());
        assert_eq!(grid.positions, vec![(0, 0)]);
        assert!(app.world().get_entity(discovered_entity).is_err());
        assert!(app.world().get_entity(cell_entity).is_err());
        assert!(app.world().get_entity(unrelated_entity).is_ok());
    }
}

pub fn spawn_packages(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    servers_query: Query<&visualizer::component::server::Server >,
    mut servers_list: Query<&mut visualizer::component::servers::Servers>,
    mut package_data_queue: ResMut<visualizer::resource::package_data_queue::PackageDataQueue>,
    directory: Res<visualizer::resource::ip_directory::IpDirectory>,
){
    let packages= package_data_queue.take();

    if packages.is_empty(){
        return;
    }
    let mut servers_list= servers_list.single_mut().unwrap();
    let mut not_found_ips:Vec<String>= Vec::new();

    for mut package in packages.into_iter(){
        // A package may have waited for its peer to appear while the server
        // list changed. Reclassify before rendering or creating an external.
        if !classify_package(&mut package.package_data, &servers_list) { continue; }
        let peer_ip = if package.package_data.inbound {
            package.package_data.src_ip.clone()
        } else {
            package.package_data.dst_ip.clone()
        };

        if not_found_ips.contains(&peer_ip) {
            package_data_queue.add(package);
            continue;
        }

        let Some(server_internal) = servers_query
            .iter()
            .find(|server| {
                server.uuid == Some(package.server_uuid)
            })
        else {
            continue;
        };

        if !server_internal.visible { continue; }

        let Some(server_peer) = servers_query
            .iter()
            .find(|server| server.ip == peer_ip)
        else {
            not_found_ips.push(peer_ip.clone());

            if !package_data_queue.watch_external(&peer_ip) {
                continue;
            }
            servers_list.add_external_server(
                peer_ip.clone(),
                directory.alias(&peer_ip).unwrap_or(&peer_ip).to_string(),
                server_internal.position,
            );

            package_data_queue.add(package);

            continue;
        };

        if server_peer.entity.is_none() || server_peer.entity_cell.is_none() {
            package_data_queue.add(package);
            continue;
        }

        if !server_peer.visible { continue; }

        let (server_source, server_target)= if package.package_data.inbound {
            (server_peer, server_internal)
        } else {
            (server_internal, server_peer)
        };

        if package.package_data.internal == Some(false) && !server_source.external && !server_target.external{
            package.package_data.internal= Some(true);
        }
        visualizer::entity::package_data_entity::create(
            &mut commands, &mut meshes, &mut materials, &mut package_data_queue.visuals, server_source, package.package_data,
            visualizer::component::package_data::PackageData{
                target: Vec3::new(server_target.position.x, server_target.position.y, 2.5)
            }
        );

    }

}


pub fn move_packages(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut Transform, &visualizer::component::package_data::PackageData)>,
) {
    //println!("Packages {}", query.count());
    let base_speed = 6.0;        
    let distance_factor = 0.8;   

    for (entity, mut transform, package_data) in &mut query {
        let to_target = package_data.target - transform.translation;
        let distance = to_target.length();

        if distance <= 0.05 {
            commands.entity(entity).despawn();
            continue;
        }

        // A mayor distancia, mayor velocidad
        let speed = base_speed + distance_factor * distance;
        let step = speed * time.delta_secs();
        let movement = if step >= distance {
            to_target
        } else {
            to_target.normalize() * step
        };

        transform.translation += movement;
    }
}
