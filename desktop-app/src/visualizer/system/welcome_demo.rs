use bevy::prelude::*;
use uuid::Uuid;

use crate::{ui::utilities::TcpdumpPacket, visualizer::{self, system::workspace_panel::Session}};

// These positions match the centers used by server_entity on the initial grid.
const POSITIONS: [(f32, f32); 3] = [(13.8, -15.8), (43.5, -33.8), (73.2, -15.8)];

#[derive(Component)]
pub(crate) struct WelcomeDemo;

#[derive(Resource)]
pub(crate) struct DemoTraffic {
    timer: Timer,
    next: usize,
}

pub fn setup(
    mut commands: Commands,
    session: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut visuals: ResMut<visualizer::entity::server_entity::ServerVisuals>,
) {
    if session.active { return; }
    commands.insert_resource(DemoTraffic { timer: Timer::from_seconds(0.35, TimerMode::Repeating), next: 0 });
    for (x, y) in POSITIONS {
        commands.spawn((
            WelcomeDemo,
            Transform::from_xyz(x, y, 0.25).with_scale(Vec3::splat(0.8)),
        )).with_children(|parent| {
            visualizer::entity::server_entity::spawn_server_visual(
                parent, &mut meshes, &mut materials, &mut visuals, false,
            );
        });
    }
}

pub fn animate(
    mut commands: Commands,
    session: Res<Session>,
    time: Res<Time>,
    traffic: Option<ResMut<DemoTraffic>>,
    demo_entities: Query<Entity, With<WelcomeDemo>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut package_queue: ResMut<visualizer::resource::package_data_queue::PackageDataQueue>,
) {
    let Some(mut traffic) = traffic else { return; };
    if session.active {
        for entity in &demo_entities { commands.entity(entity).despawn(); }
        commands.remove_resource::<DemoTraffic>();
        return;
    }
    if !traffic.timer.tick(time.delta()).just_finished() { return; }
    let source = traffic.next % POSITIONS.len();
    let target = (source + 1 + (traffic.next / POSITIONS.len()) % 2) % POSITIONS.len();
    let inbound = traffic.next % 2 == 0;
    let internal = traffic.next % 3 != 0;
    traffic.next += 1;
    let (x, y) = POSITIONS[source];
    let (target_x, target_y) = POSITIONS[target];
    let server = visualizer::component::server::Server {
        ip: String::new(), name: String::new(), external: false, uuid: Some(Uuid::new_v4()),
        entity: None, entity_cell: None, entity_disk_load: None, entity_cpu_load: None,
        entity_ram_load: None, position: Vec3::new(x, y, 0.25), visible: true,
    };
    let packet = TcpdumpPacket {
        src_ip: String::new(), dst_ip: String::new(), size: 512,
        inbound, internal: Some(internal),
    };
    let entity = visualizer::entity::package_data_entity::create(
        &mut commands, &mut meshes, &mut materials, &mut package_queue.visuals, &server, packet,
        visualizer::component::package_data::PackageData { target: Vec3::new(target_x, target_y, 2.5) },
    );
    commands.entity(entity).insert(WelcomeDemo);
}
