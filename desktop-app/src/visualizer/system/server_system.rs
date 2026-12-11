use bevy::{ecs::{query::{Added, Changed, Or}, system::Query}};
use bevy::prelude::*;
use bevy_fontmesh::TextMesh;

use crate::{ui::{self, utilities::{ServerMetrics, ServerTraffic::Package}}, visualizer};

#[derive(Resource)]
pub struct CaptureEvents {
    tx: std::sync::mpsc::Sender<ui::utilities::ServerTraffic>,
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<ui::utilities::ServerTraffic>>,
}

impl Default for CaptureEvents {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { tx, rx: std::sync::Mutex::new(rx) }
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use uuid::Uuid;
    use visualizer::component::server::{CaptureDirection, CaptureStatus, MetricStatus, Server, ServerMetrics as SceneMetrics};

    fn server(uuid: Uuid) -> Server {
        Server { ip: "192.0.2.1".into(), name: "test".into(), external: false, uuid: Some(uuid), entity: None,
            entity_cell: None, entity_disk_load: None, entity_cpu_load: None, entity_ram_load: None,
            position: Vec3::ZERO, visible: true }
    }

    #[test]
    fn flower_distinguishes_starting_active_and_failed_capture() {
        use visualizer::component::server::ServerState;
        let mut capture = CaptureStatus { inbound: CaptureDirection::Connecting, outbound: CaptureDirection::Connecting };
        assert_eq!(flower_state(&ServerState::Connecting, None), FlowerState::Pending);
        assert_eq!(flower_state(&ServerState::Inline, Some(&capture)), FlowerState::Pending);
        capture.inbound = CaptureDirection::Active;
        capture.outbound = CaptureDirection::Active;
        assert_eq!(flower_state(&ServerState::Inline, Some(&capture)), FlowerState::Active);
        capture.outbound = CaptureDirection::Error("stopped".into());
        assert_eq!(flower_state(&ServerState::Inline, Some(&capture)), FlowerState::Error);
        assert_eq!(flower_state(&ServerState::Error, None), FlowerState::Error);
    }

    #[test]
    fn capture_directions_report_start_and_failure_independently() {
        let mut app = App::new();
        let events = CaptureEvents::default();
        let uuid = Uuid::new_v4();
        events.tx.send(ui::utilities::ServerTraffic::Started(uuid, true)).unwrap();
        events.tx.send(ui::utilities::ServerTraffic::Error(uuid, false, "capture stopped".into())).unwrap();
        app.insert_resource(events).add_systems(Update, receive_capture_events);
        let id = app.world_mut().spawn((server(uuid), CaptureStatus { inbound: CaptureDirection::Connecting, outbound: CaptureDirection::Connecting })).id();
        app.update();
        let capture = app.world().get::<CaptureStatus>(id).unwrap();
        assert!(matches!(capture.inbound, CaptureDirection::Active));
        assert!(matches!(&capture.outbound, CaptureDirection::Error(error) if error == "capture stopped"));
    }

    #[test]
    fn retry_only_restarts_failed_directions_and_marks_them_connecting() {
        let mut status = CaptureStatus {
            inbound: CaptureDirection::Error("sudo: a password is required".into()),
            outbound: CaptureDirection::Active,
        };
        assert_eq!(take_failed_directions(&mut status), vec![true]);
        assert!(matches!(status.inbound, CaptureDirection::Connecting));
        assert!(matches!(status.outbound, CaptureDirection::Active));
        assert!(take_failed_directions(&mut status).is_empty());
        status.outbound = CaptureDirection::Error("stopped".into());
        assert_eq!(take_failed_directions(&mut status), vec![false]);
        assert!(matches!(status.outbound, CaptureDirection::Connecting));
    }

    #[test]
    fn metrics_failure_keeps_last_reading_and_reports_error() {
        let mut app = App::new();
        let timer = visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer::default();
        let uuid = Uuid::new_v4();
        let mut model = server(uuid);
        let id = app.world_mut().spawn_empty().id();
        model.entity = Some(id);
        app.world_mut().entity_mut(id).insert(model);
        timer.tx.send(ServerMetrics::Done(uuid, 0.2, 0.3, 0.4, Some(1_073_741_824))).unwrap();
        app.insert_resource(timer)
            .init_resource::<visualizer::resource::metrics_history::MetricsHistory>()
            .add_systems(Update, receive_metrics);
        app.update();
        assert_eq!(app.world().get::<SceneMetrics>(id).unwrap().cpu, 0.2);
        assert_eq!(app.world().get::<visualizer::component::server::ServerCapacity>(id).unwrap().ram_total_bytes, 1_073_741_824);
        assert!(app.world().get::<MetricStatus>(id).unwrap().last_success.is_some());
        app.world().resource::<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>().tx.send(ServerMetrics::Error(uuid, "timeout".into(), None)).unwrap();
        app.update();
        assert_eq!(app.world().get::<SceneMetrics>(id).unwrap().cpu, 0.2);
        assert_eq!(app.world().get::<visualizer::component::server::ServerCapacity>(id).unwrap().ram_total_bytes, 1_073_741_824);
        assert_eq!(app.world().get::<MetricStatus>(id).unwrap().error.as_deref(), Some("timeout"));
        app.world().resource::<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>().tx.send(ServerMetrics::Done(uuid, 1.5, 0.3, 0.4, None)).unwrap();
        app.update();
        assert_eq!(app.world().get::<SceneMetrics>(id).unwrap().cpu, 0.2);
        assert!(app.world().get::<MetricStatus>(id).unwrap().error.as_deref().unwrap().contains("valid range"));
        app.world().resource::<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>().tx
            .send(ServerMetrics::Done(uuid, 0.1, 0.5, 0.6, None)).unwrap();
        app.update();
        assert_eq!(app.world().get::<SceneMetrics>(id).unwrap().ram, 0.5);
        assert_eq!(app.world().get::<MetricStatus>(id).unwrap().error, None);
        assert_eq!(app.world().get::<visualizer::component::server::ServerCapacity>(id).unwrap().ram_total_bytes, 1_073_741_824);
    }

    #[test]
    fn capacity_is_updated_when_partial_metrics_fail() {
        let mut app = App::new();
        let timer = visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer::default();
        let uuid = Uuid::new_v4();
        let mut model = server(uuid);
        let id = app.world_mut().spawn_empty().id();
        model.entity = Some(id);
        app.world_mut().entity_mut(id).insert(model);
        timer.tx.send(ServerMetrics::Error(uuid, "disk unavailable".into(), Some(68_719_476_736))).unwrap();
        app.insert_resource(timer)
            .init_resource::<visualizer::resource::metrics_history::MetricsHistory>()
            .add_systems(Update, receive_metrics);
        app.update();
        assert_eq!(app.world().get::<visualizer::component::server::ServerCapacity>(id).unwrap().ram_total_bytes, 68_719_476_736);
        assert!(app.world().get::<SceneMetrics>(id).is_none());
        assert_eq!(app.world().get::<MetricStatus>(id).unwrap().error.as_deref(), Some("disk unavailable"));
    }

    #[test]
    fn metric_label_and_bar_reflect_values_and_stale_status() {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>().add_systems(Update, update_metrics);
        let text_material = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let bar_material = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let root = app.world_mut().spawn_empty().id();
        let fill = app.world_mut().spawn((Transform::default(), Visibility::Hidden, MeshMaterial3d(bar_material.clone()))).id();
        let label = app.world_mut().spawn((
            MetricValueLabel { server: root, kind: MetricKind::Cpu },
            TextMesh { text: "CPU  —".into(), ..default() },
            MeshMaterial3d(text_material.clone()),
        )).id();
        let mut component = server(Uuid::new_v4());
        component.entity = Some(root);
        component.entity_cpu_load = Some(fill);
        app.world_mut().entity_mut(root).insert((component, SceneMetrics { cpu: 0.23, ram: 0.5, disk: 0.8 }, MetricStatus::default()));
        app.update();
        assert_eq!(app.world().get::<TextMesh>(label).unwrap().text, "CPU  23%");
        assert_eq!(app.world().get::<Transform>(fill).unwrap().scale.x, 0.23);
        assert_eq!(*app.world().get::<Visibility>(fill).unwrap(), Visibility::Inherited);
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().get(&text_material).unwrap().base_color, Color::srgb_u8(226, 233, 243));
        app.world_mut().get_mut::<MetricStatus>(root).unwrap().error = Some("unavailable".into());
        app.update();
        assert_eq!(app.world().get::<TextMesh>(label).unwrap().text, "CPU  23%");
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().get(&text_material).unwrap().base_color, Color::srgb_u8(110, 122, 137));
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().get(&bar_material).unwrap().base_color, metrics_color(0.23, true));
    }

    #[test]
    fn metric_billboards_follow_camera_rotation_without_moving() {
        let mut app = App::new();
        app.add_systems(Update, orient_metric_labels);
        let rotation = Quat::from_rotation_y(0.3) * Quat::from_rotation_x(-0.48);
        app.world_mut().spawn((Camera3d::default(), Transform::from_rotation(rotation)));
        let position = metric_billboard_position(MetricKind::Ram);
        let billboard = app.world_mut().spawn((MetricBillboard, Transform::from_translation(position))).id();
        app.update();
        let transform = app.world().get::<Transform>(billboard).unwrap();
        assert_eq!(transform.rotation, rotation);
        assert_eq!(transform.translation, position);
        assert!(position.z > 2.30, "RAM label must be above its module");
    }
}

pub fn refresh_external_aliases(
    directory: Res<visualizer::resource::ip_directory::IpDirectory>,
    mut server_list: Query<&mut visualizer::component::servers::Servers>,
    mut servers: Query<(Entity, &mut visualizer::component::server::Server)>,
    children: Query<&Children>,
    mut labels: Query<(&mut TextMesh, &mut Transform), With<visualizer::entity::server_entity::ServerNameLabel>>,
) {
    if !directory.is_changed() { return; }
    if let Ok(mut list) = server_list.single_mut() {
        for server in &mut list.list {
            if server.external {
                server.name = directory.alias(&server.ip).unwrap_or(&server.ip).to_string();
            }
        }
    }
    for (entity, mut server) in &mut servers {
        if !server.external { continue; }
        let name = directory.alias(&server.ip).unwrap_or(&server.ip).to_string();
        if server.name == name { continue; }
        server.name = name.clone();
        for child in children.iter_descendants(entity) {
            if let Ok((mut label, mut transform)) = labels.get_mut(child) {
                label.text = name.clone();
                transform.translation.x = -(name.len() as f32 * 0.14);
            }
        }
    }
}

pub fn create(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut grid_query: Query<&mut visualizer::component::grid::Grid>,
    mut servers_query: Query<
        &mut visualizer::component::servers::Servers, 
        Or<(Added<visualizer::component::servers::Servers>, Changed<visualizer::component::servers::Servers>)>
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut visuals: ResMut<visualizer::entity::server_entity::ServerVisuals>,
) 
{
    let mut grid= grid_query.single_mut().unwrap();
    
    if servers_query.single().is_err() {
        return;
    }

    let mut servers= servers_query.single_mut().unwrap();

    let preferred_positions = servers.preferred_positions.clone();
    let mut internal_positions: Vec<Vec3> = servers.list.iter()
        .filter(|server| !server.external && server.entity.is_some())
        .map(|server| server.position)
        .collect();
    for server in servers.list.iter_mut() {
        if server.entity != None {
            continue;   
        }
        let cell = if server.external {
            match preferred_positions.get(&server.ip) {
                Some(position) => grid.get_free_cell_near(*position),
                None => grid.get_free_cell(),
            }
        } else {
            grid.get_free_internal_cell(&internal_positions)
        };
        server.entity= Some(visualizer::entity::server_entity::create(
            &mut commands, &asset_server, cell.clone(), server, &mut materials, &mut meshes, &mut visuals
        ));
        if !server.external {
            internal_positions.push(server.position);
        }
    }

}

pub fn attach_cell_entity(
    mut commands: Commands,
    mut servers_query: Query<(Entity, &mut visualizer::component::server::Server, &visualizer::component::cell::Cell)>,
    cells_query: Query<(Entity, &visualizer::component::cell::Cell), Without<visualizer::component::server::Server>>,
) 
{
    for (server_entity, mut server, server_cell) in servers_query.iter_mut() {
        if server.entity_cell != None{
            continue;
        }
        if let Some(cell_entity) = cells_query.iter().find(|(_, cell)| cell.uuid == server_cell.uuid).map(|(e, _)| e) {
            server.entity_cell = Some(cell_entity);
            if server.external {
                commands.entity(cell_entity).insert(visualizer::component::cell::CellType::External);
            } else {
                commands.entity(cell_entity).insert(visualizer::component::cell::CellType::Internal);
            }
            commands.entity(server_entity).insert(
                visualizer::component::server::ServerReady::default()
            );
        }
    }

}


pub fn connect(
    mut commands: Commands,
    server_list: Query<&visualizer::component::servers::Servers>,
    query_servers: Query<
        (
            Entity, &mut visualizer::component::server::Server
        ),
        Added<visualizer::component::server::ServerReady>,
    >,
    log: ResMut<visualizer::resource::log_buffer::LogBuffer>,
) 
{
    let server_list= server_list.single().unwrap();
    let server_list= server_list.list_original_servers.clone();
    
    for (server_entity,server_component) in query_servers {
        if server_component.external == true {
            continue;
        }
        let core_server= server_list.iter().find(
            |server| server.uuid == server_component.uuid
        ).unwrap().clone();

        let (tx, rx) = std::sync::mpsc::channel::<ui::utilities::ExecutionState>();

        commands.entity(server_entity).insert(
            visualizer::component::server::ServerState::Connecting
        );
        std::thread::spawn(move || {
            core_server.async_test_ssh_connection(tx);
        });

        let tx_log_thread= log.tx.clone();
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                tx_log_thread.send(msg).unwrap();
            }
        });

    }
}


#[derive(Debug, PartialEq, Eq)]
enum FlowerState { Pending, Active, Error }

fn flower_state(
    state: &visualizer::component::server::ServerState,
    capture: Option<&visualizer::component::server::CaptureStatus>,
) -> FlowerState {
    use visualizer::component::server::{CaptureDirection, ServerState};
    match (state, capture) {
        (ServerState::Error, _) => FlowerState::Error,
        (ServerState::Connecting, _) => FlowerState::Pending,
        (ServerState::Inline, Some(capture)) => match (&capture.inbound, &capture.outbound) {
            (CaptureDirection::Error(_), _) | (_, CaptureDirection::Error(_)) => FlowerState::Error,
            (CaptureDirection::Active, CaptureDirection::Active) => FlowerState::Active,
            _ => FlowerState::Pending,
        },
        (ServerState::Inline, None) => FlowerState::Pending,
    }
}

pub fn refresh_connection_state(
    mut commands: Commands,
    children: Query<&Children>,
    mesh_query: Query< Entity, With<MeshMaterial3d<StandardMaterial>>, >,

    mut materials: ResMut<Assets<StandardMaterial>>,
    servers_query: Query<
        (&visualizer::component::server::Server, Ref<visualizer::component::server::ServerState>, Option<&visualizer::component::server::CaptureStatus>),
        Or<(Changed<visualizer::component::server::ServerState>, Changed<visualizer::component::server::CaptureStatus>)>,
    >,
    pulsing: Query<(), With<visualizer::component::cell::PulsingCell>>,
    name_query: Query<&Name>,
) {
    for (server, state, capture) in &servers_query {
        let Some(cell_entity) = server.entity_cell else {
            continue;
        };

        if *state == visualizer::component::server::ServerState::Inline && state.is_changed() {
                commands
                    .entity(server.entity.unwrap())
                    .insert(visualizer::component::server::ServerReadyMetrics::default());
        }
        let visual = flower_state(&state, capture);
        if visual == FlowerState::Pending {
            if pulsing.get(cell_entity).is_err() {
                commands.entity(cell_entity).insert(visualizer::component::cell::PulsingCell::start());
            }
        } else if pulsing.get(cell_entity).is_ok() {
            commands.entity(cell_entity).insert(visualizer::component::cell::PulsingCell::stop());
        }

        let (border_color, border_emissive) = match visual {
            FlowerState::Active => {
                (
                    // Verde oscuro
                    Color::srgb_u8(0x12, 0x78, 0x58),
                    // Glow verde
                    LinearRgba::rgb(0.03, 0.75, 0.32))
            }

            FlowerState::Error => {
                (
                    Color::srgb_u8(0x9A, 0x30, 0x38),
                    LinearRgba::rgb(0.90, 0.05, 0.06),
                )
            }
            FlowerState::Pending => {
                (
                    Color::srgb_u8(0x9A, 0x65, 0x20),
                    LinearRgba::rgb(0.85, 0.36, 0.03),
                )
            }
        };

        let border_material = materials.add(
            StandardMaterial {
                base_color: border_color,
                emissive: border_emissive,
                metallic: 0.0,
                perceptual_roughness: 0.70,
                ..default()
            }
        );

        for descendant in children.iter_descendants(cell_entity) {
            let Ok(name) = name_query.get(descendant) else {
                continue;
            };

            let name = name.as_str();

            if !name.starts_with("external_border") && name != "internal_border" { continue; }

            for child in children.iter_descendants(descendant) {
                if !mesh_query.contains(child) {
                    continue;
                }

                commands
                    .entity(child)
                    .insert(
                        MeshMaterial3d(
                            border_material.clone()
                        )
                    );
            }
        }
    }
}




pub fn capture_traffic(
    mut commands: Commands,
    server_list: Query<&visualizer::component::servers::Servers>,
    servers_query: Query<
        (Entity, &visualizer::component::server::Server, &visualizer::component::server::ServerState),
        Or<(Added<visualizer::component::server::ServerState>,Changed<visualizer::component::server::ServerState>)>,
    >,
    package_data_queue: Res<visualizer::resource::package_data_queue::PackageDataQueue>,
    capture_events: Res<CaptureEvents>,
){
    let Ok(original_servers) = server_list.single() else {
        return;
    };
    
    for (entity, server_component, state) in servers_query {

        if *state != visualizer::component::server::ServerState::Inline{
            continue;
        }
        
        let Some(core_server) = original_servers
            .list_original_servers
            .iter()
            .find(|server| server.uuid == server_component.uuid)
            .cloned()
        else {
            continue;
        };

        commands.entity(entity).insert(visualizer::component::server::CaptureStatus {
            inbound: visualizer::component::server::CaptureDirection::Connecting,
            outbound: visualizer::component::server::CaptureDirection::Connecting,
        });

        start_capture_direction(core_server.clone(), false, &package_data_queue, &capture_events);
        start_capture_direction(core_server, true, &package_data_queue, &capture_events);
    }
}

fn start_capture_direction(
    core_server: crate::core::server::manager::Server,
    inbound: bool,
    package_data_queue: &visualizer::resource::package_data_queue::PackageDataQueue,
    capture_events: &CaptureEvents,
) {
        let (tx, rx) = std::sync::mpsc::sync_channel::<ui::utilities::ServerTraffic>(4096);
        core_server.async_run_tcpdump(tx, inbound);
        let tx_packages = package_data_queue.tx.clone();
        let tx_status = capture_events.tx.clone();
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                match msg {
                    ui::utilities::ServerTraffic::Activity(_, package) => {
                        tx_packages.record_activity(&package);
                    }
                    Package(server_uuid, package) => {
                        // Classify against the current server list on the main
                        // thread, not the snapshot from when capture started.
                        tx_packages
                            .send(visualizer::component::package_data::RawPackage {
                                server_uuid,
                                package_data: package,
                            })
                            .unwrap();
                    }
                    other => { let _ = tx_status.send(other); }
                }
            }
        });
}

/// Retry only stopped directions. Active capture workers must not be duplicated.
pub fn retry_failed_capture(
    server: &crate::core::server::manager::Server,
    status: &mut visualizer::component::server::CaptureStatus,
    package_data_queue: &visualizer::resource::package_data_queue::PackageDataQueue,
    capture_events: &CaptureEvents,
) {
    for inbound in take_failed_directions(status) {
        start_capture_direction(server.clone(), inbound, package_data_queue, capture_events);
    }
}

fn take_failed_directions(status: &mut visualizer::component::server::CaptureStatus) -> Vec<bool> {
    use visualizer::component::server::CaptureDirection;
    let mut directions = Vec::new();
    for (inbound, direction) in [(true, &mut status.inbound), (false, &mut status.outbound)] {
        if matches!(direction, CaptureDirection::Error(_)) {
            *direction = CaptureDirection::Connecting;
            directions.push(inbound);
        }
    }
    directions
}

pub fn receive_capture_events(
    events: Res<CaptureEvents>,
    mut servers: Query<(&visualizer::component::server::Server, &mut visualizer::component::server::CaptureStatus)>,
) {
    use ui::utilities::ServerTraffic;
    use visualizer::component::server::CaptureDirection;
    let Ok(rx) = events.rx.lock() else { return; };
    while let Ok(event) = rx.try_recv() {
        let (uuid, inbound, state) = match event {
            ServerTraffic::Started(uuid, inbound) => (uuid, inbound, CaptureDirection::Active),
            ServerTraffic::Error(uuid, inbound, error) => (uuid, inbound, CaptureDirection::Error(error)),
            ServerTraffic::Package(_, _) | ServerTraffic::Activity(_, _) => continue,
        };
        if let Some((_, mut status)) = servers.iter_mut().find(|(server, _)| server.uuid == Some(uuid)) {
            if inbound { status.inbound = state; } else { status.outbound = state; }
        }
    }
}


// Billboard positions match the CPU, RAM and disk modules on the flower.
// They are local to the server root, which has a scale of 0.8.
const METRIC_BAR_WIDTH: f32 = 2.8;

#[derive(Clone, Copy)]
enum MetricKind { Cpu, Ram, Disk }

#[derive(Component)]
pub struct MetricValueLabel { server: Entity, kind: MetricKind }

#[derive(Component)]
pub struct MetricBillboard;

fn metric_billboard_position(kind: MetricKind) -> Vec3 {
    match kind {
        MetricKind::Cpu => Vec3::new(-4.6875, 2.8125, 2.6),
        MetricKind::Ram => Vec3::new(4.6875, 2.8125, 3.1),
        MetricKind::Disk => Vec3::new(0.0, -5.625, 2.4),
    }
}

fn metric_value_label(kind: MetricKind, metrics: &visualizer::component::server::ServerMetrics) -> String {
    let (name, value) = match kind {
        MetricKind::Cpu => ("CPU", metrics.cpu),
        MetricKind::Ram => ("RAM", metrics.ram),
        MetricKind::Disk => ("Disk", metrics.disk),
    };
    format!("{name}  {:.0}%", value * 100.0)
}

pub fn start_capture_metrics(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut servers_query: Query<
        (Entity, &mut visualizer::component::server::Server),
        Added<visualizer::component::server::ServerReady>,
    >,
) {
    if servers_query.is_empty() { return; }
    let bar_mesh = meshes.add(Cuboid::new(METRIC_BAR_WIDTH, 0.12, 0.04));
    let card_mesh = meshes.add(Cuboid::new(3.25, 1.25, 0.06));
    let card = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(13, 20, 30), unlit: true, ..default()
    });
    let background = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(36, 50, 68), unlit: true, ..default()
    });
    for (server_entity, mut server) in &mut servers_query {
        if server.external { continue; }
        let mut build = |kind: MetricKind, name: &str| {
            let mut fill = None;
            commands.entity(server_entity).with_children(|root| {
                root.spawn((MetricBillboard, Transform::from_translation(metric_billboard_position(kind)), Visibility::default()))
                    .with_children(|billboard| {
                        billboard.spawn((Mesh3d(card_mesh.clone()), MeshMaterial3d(card.clone()),
                            Transform::from_xyz(0.0, 0.35, -0.08)));
                        billboard.spawn((
                            MetricValueLabel { server: server_entity, kind },
                            TextMesh {
                                text: format!("{name}  —"),
                                font: asset_server.load("fonts/Fira_Sans/FiraSans-ExtraLight.ttf"),
                                ..default()
                            },
                            MeshMaterial3d(materials.add(StandardMaterial {
                                base_color: Color::srgb_u8(121, 135, 151), unlit: true, ..default()
                            })),
                            // TextMesh defaults to top-left anchoring, so the
                            // bar sits below, instead of behind, the glyphs.
                            Transform::from_xyz(-1.35, 0.82, 0.02).with_scale(Vec3::splat(0.65)),
                        ));
                        billboard.spawn((Mesh3d(bar_mesh.clone()), MeshMaterial3d(background.clone()),
                            Transform::from_xyz(0.0, 0.0, 0.0)));
                        fill = Some(billboard.spawn((
                            Mesh3d(bar_mesh.clone()),
                            MeshMaterial3d(materials.add(StandardMaterial {
                                base_color: Color::srgb_u8(47, 128, 237), unlit: true, ..default()
                            })),
                            Transform::from_xyz(0.0, 0.0, 0.06), Visibility::Hidden,
                        )).id());
                    });
            });
            fill
        };
        server.entity_cpu_load = build(MetricKind::Cpu, "CPU");
        server.entity_ram_load = build(MetricKind::Ram, "RAM");
        server.entity_disk_load = build(MetricKind::Disk, "Disk");
    }
}

/// TextMesh faces local +Z, which is the direction from the camera toward the
/// viewer. The camera's orientation therefore keeps each label facing it.
pub fn orient_metric_labels(
    camera: Query<&Transform, (With<Camera3d>, Without<MetricBillboard>)>,
    mut billboards: Query<&mut Transform, With<MetricBillboard>>,
) {
    let Ok(camera) = camera.single() else { return; };
    for mut billboard in &mut billboards {
        billboard.rotation = camera.rotation;
    }
}


pub fn get_metrics(
    mut commands: Commands,
    server_list: Query<&visualizer::component::servers::Servers>,
    time: Res<Time>,
    mut metrics_timer: ResMut<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>,
    query_servers: Query<
        (Entity, &visualizer::component::server::Server),
        (With<visualizer::component::server::ServerReadyMetrics>, Without<visualizer::component::server::ObtainingServerMetrics>)
    >,
)
{
    if !metrics_timer.timer.tick(time.delta()).just_finished() {
        return;
    }

    let Ok(original_servers) = server_list.single() else {
        return;
    };

    for (server_entity, server_component) in query_servers.iter() {
        
        let Some(core_server) = original_servers
            .list_original_servers
            .iter()
            .find(|server| server.uuid == server_component.uuid)
            .cloned()
        else {
            continue;
        };

        let tx= metrics_timer.tx.clone();
        commands
            .entity(server_entity)
            .insert(visualizer::component::server::ObtainingServerMetrics::default());
        core_server.async_get_metrics_avg(tx);

    }

}

pub fn get_metrics_first(
    mut commands: Commands,
    server_list: Query<&visualizer::component::servers::Servers>,
    metrics_timer: ResMut<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>,
    query_servers: Query<
        (Entity, &visualizer::component::server::Server),
        Added<visualizer::component::server::ServerReadyMetrics>
    >,
)
{
    let Ok(original_servers) = server_list.single() else {
        return;
    };

    for (server_entity, server_component) in query_servers.iter() {
        
        let Some(core_server) = original_servers
            .list_original_servers
            .iter()
            .find(|server| server.uuid == server_component.uuid)
            .cloned()
        else {
            continue;
        };

        let tx= metrics_timer.tx.clone();
        commands
            .entity(server_entity)
            .insert(visualizer::component::server::ObtainingServerMetrics::default());
        core_server.async_get_metrics_avg(tx);

    }

}


pub fn receive_metrics(
    mut commands: Commands,
    metrics_timer: Res<visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer>,
    mut history: ResMut<visualizer::resource::metrics_history::MetricsHistory>,
    query_servers: Query< &visualizer::component::server::Server >,
    mut statuses: Query<&mut visualizer::component::server::MetricStatus>,
)
{
    let Ok(rx) = metrics_timer.rx.lock() else {
        return;
    };

    while let Ok(metrics) = rx.try_recv() {
        let metrics = match metrics {
            ServerMetrics::Done(uuid, cpu, ram, disk, capacity)
                if query_servers.iter().any(|server| server.uuid == Some(uuid) && server.entity.is_some()) => {
                    if history.record(uuid, cpu, ram, disk) {
                        ServerMetrics::Done(uuid, cpu, ram, disk, capacity)
                    } else {
                        ServerMetrics::Error(uuid, "Server returned metrics outside the valid range".into(), capacity)
                    }
                }
            other => other,
        };
        match metrics {
            ServerMetrics::Done(server_uuid, cpu, ram, disk, capacity)=> {
                if let Some(server) = query_servers.iter().find(|server| server.uuid == Some(server_uuid)){
                    if let Some(entity) = server.entity {
                        if let Some(ram_total_bytes) = capacity.filter(|bytes| *bytes > 0) {
                            commands.entity(entity).insert(visualizer::component::server::ServerCapacity { ram_total_bytes });
                        }
                        commands.entity(entity)
                            .insert(visualizer::component::server::ServerMetrics{
                                cpu, ram, disk,
                            })
                            .insert(visualizer::component::server::MetricStatus {
                                last_success: Some(std::time::SystemTime::now()), error: None,
                            })
                            .remove::<visualizer::component::server::ObtainingServerMetrics>();
                    }
                }
            }
            ServerMetrics::Error(uuid, error, capacity)=> {
                if let Some(server) = query_servers.iter().find(|server| server.uuid == Some(uuid)) {
                    if let Some(entity) = server.entity {
                        if let Some(ram_total_bytes) = capacity.filter(|bytes| *bytes > 0) {
                            commands.entity(entity).insert(visualizer::component::server::ServerCapacity { ram_total_bytes });
                        }
                        history.mark_gap(uuid);
                        if let Ok(mut status) = statuses.get_mut(entity) {
                            status.error = Some(error.clone());
                        } else {
                            commands.entity(entity).insert(visualizer::component::server::MetricStatus {
                                last_success: None, error: Some(error.clone()),
                            });
                        }
                        commands.entity(entity)
                            .remove::<visualizer::component::server::ObtainingServerMetrics>();
                    }
                }
                println!("Error receive_metrics: {}", error);
            }
        }
    }

}

pub fn update_metrics(
    mut commands: Commands,
    mut transforms: Query<&mut Transform>,
    mut labels: Query<(&MetricValueLabel, &mut TextMesh, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mesh_materials: Query<&MeshMaterial3d<StandardMaterial>>,
    query_servers: Query<
        (&visualizer::component::server::Server, &visualizer::component::server::ServerMetrics, Option<&visualizer::component::server::MetricStatus>),
        Or<(Changed<visualizer::component::server::Server>, Changed<visualizer::component::server::ServerMetrics>, Changed<visualizer::component::server::MetricStatus>)>
    >,
)
{
    for (server, metrics, status) in query_servers{
        let stale = status.is_some_and(|status| status.error.is_some());
        if let Some(server_entity) = server.entity {
            for (label, mut text, material) in &mut labels {
                if label.server == server_entity {
                    text.text = metric_value_label(label.kind, metrics);
                    if let Some(mut material) = materials.get_mut(&material.0) {
                        material.base_color = if stale { Color::srgb_u8(110, 122, 137) }
                            else { Color::srgb_u8(226, 233, 243) };
                    }
                }
            }
        }
        for (entity, usage) in [
            (server.entity_cpu_load, metrics.cpu),
            (server.entity_ram_load, metrics.ram),
            (server.entity_disk_load, metrics.disk),
        ] {
            let Some(entity) = entity else { continue; };
            if let Ok(mut transform) = transforms.get_mut(entity) {
                transform.scale.x = usage;
                transform.translation.x = -METRIC_BAR_WIDTH * (1.0 - usage) / 2.0;
            }
            if let Ok(handle) = mesh_materials.get(entity) {
                if let Some(mut material) = materials.get_mut(&handle.0) {
                    material.base_color = metrics_color(usage, stale);
                }
            }
            commands.entity(entity).insert(Visibility::Inherited);
        }
    }

}

fn metrics_color(usage: f32, stale: bool) -> Color {
    if stale {
        return Color::srgb_u8(68, 77, 88);
    }
    if usage <= 0.25 { Color::srgb_u8(47, 128, 237) }
    else if usage <= 0.50 { Color::srgb_u8(24, 179, 104) }
    else if usage <= 0.75 { Color::srgb_u8(233, 162, 59) }
    else { Color::srgb_u8(0xD9, 0x4A, 0x4A) }
}
