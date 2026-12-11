use bevy::{prelude::*, sprite::Text2dShadow};
use bevy_egui::{EguiContexts, egui};
use bevy_fontmesh::TextMesh;

use crate::visualizer;

#[derive(Component)]
pub struct ServerNameLabel;

#[derive(Component)]
pub struct ServerNameBillboard;

#[derive(Component)]
pub struct ServerNameBackdrop;

/// Meshes and materials are shared by every server, including the welcome scene.
#[derive(Resource, Default)]
pub struct ServerVisuals {
    hex: Option<Handle<Mesh>>,
    cylinder: Option<Handle<Mesh>>,
    box_mesh: Option<Handle<Mesh>>,
    dark: Option<Handle<StandardMaterial>>,
    casing: Option<Handle<StandardMaterial>>,
    edge: Option<Handle<StandardMaterial>>,
    board: Option<Handle<StandardMaterial>>,
    cabinet: Option<Handle<StandardMaterial>>,
    disk_metal: Option<Handle<StandardMaterial>>,
    indicator: Option<Handle<StandardMaterial>>,
    external: Option<Handle<StandardMaterial>>,
}

/// Parent of the procedural hardware; its transform stays fixed as metrics change.
#[derive(Component)]
pub struct ServerVisualBody;

/// Main tower on the central hexagon; its height reflects detected RAM capacity.
#[derive(Component)]
pub(crate) struct CentralServerCabinet;

/// Additional RAM sticks are revealed only when the measured capacity warrants it.
#[derive(Component)]
pub(crate) struct ServerCapacityDetail(u64);

/// The floor is XY and Z is height. Components sit on the centers of three
/// flower petals after applying the server root's 0.8 scale.
pub fn spawn_server_visual(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    visuals: &mut ServerVisuals,
    external: bool,
) -> Entity {
    let hex = visuals.hex.get_or_insert_with(|| meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(6))).clone();
    let cylinder = visuals.cylinder.get_or_insert_with(|| meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(24))).clone();
    let block = visuals.box_mesh.get_or_insert_with(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0))).clone();
    let dark = visuals.dark.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(36, 49, 61), metallic: 0.04, perceptual_roughness: 0.95, ..default()
    })).clone();
    let casing = visuals.casing.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(105, 119, 132), metallic: 0.08, perceptual_roughness: 0.91, ..default()
    })).clone();
    let edge = visuals.edge.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(153, 170, 181), metallic: 0.08, perceptual_roughness: 0.90, ..default()
    })).clone();
    let board = visuals.board.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(43, 134, 112), metallic: 0.03, perceptual_roughness: 0.95, ..default()
    })).clone();
    let cabinet = visuals.cabinet.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(72, 94, 112), metallic: 0.04, perceptual_roughness: 0.94, ..default()
    })).clone();
    let disk_metal = visuals.disk_metal.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(91, 139, 155), metallic: 0.07, perceptual_roughness: 0.90, ..default()
    })).clone();
    // This is a neutral decorative detail, not a connection-status indicator.
    let indicator = visuals.indicator.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(183, 171, 133), metallic: 0.0, perceptual_roughness: 1.0, ..default()
    })).clone();
    let external_material = visuals.external.get_or_insert_with(|| materials.add(StandardMaterial {
        base_color: Color::srgb_u8(49, 75, 94), metallic: 0.08, perceptual_roughness: 0.9, ..default()
    })).clone();
    let rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);

    parent.spawn((ServerVisualBody, Transform::default(), Visibility::default()))
        .with_children(|body| {
            if external {
                // A compact peer has no implied capacity or SSH state.
                for (radius, height, z, material) in [
                    (1.25, 0.22, 0.15, dark.clone()),
                    (1.02, 0.55, 0.5, external_material.clone()),
                    (0.82, 0.12, 0.84, edge.clone()),
                ] {
                    body.spawn((Mesh3d(hex.clone()), MeshMaterial3d(material), Transform {
                        translation: Vec3::new(0.0, 0.0, z), rotation,
                        scale: Vec3::new(radius, height, radius),
                    }));
                }
                return;
            }

            // Keep the cabinet grouped so capacity can change its height without
            // moving the separate CPU, RAM, disk or their labels.
            body.spawn((CentralServerCabinet, Transform::default(), Visibility::default()))
                .with_children(|rack| {
                    let mut part = |p: Vec3, size: Vec3, mat: &Handle<StandardMaterial>| {
                        rack.spawn((Mesh3d(block.clone()), MeshMaterial3d(mat.clone()),
                            Transform::from_translation(p).with_scale(size)));
                    };
                    part(Vec3::new(0.0, 0.0, 0.23), Vec3::new(2.9, 2.5, 0.24), &dark);
                    part(Vec3::new(0.0, 0.0, 1.82), Vec3::new(2.55, 2.2, 3.0), &cabinet);
                    part(Vec3::new(0.0, 0.0, 3.38), Vec3::new(2.70, 2.34, 0.16), &edge);
                    for x in [-1.17, 1.17] {
                        part(Vec3::new(x, -1.15, 1.82), Vec3::new(0.14, 0.12, 2.82), &edge);
                    }
                    for i in 0..4 {
                        let z = 0.72 + i as f32 * 0.68;
                        part(Vec3::new(0.0, -1.13, z), Vec3::new(2.12, 0.10, 0.55), &dark);
                        part(Vec3::new(0.0, -1.20, z), Vec3::new(1.91, 0.07, 0.40), &casing);
                        part(Vec3::new(-0.74, -1.25, z), Vec3::new(0.12, 0.05, 0.23), &edge);
                        // Decorative neutral inset; connection state is shown on the flower.
                        part(Vec3::new(0.73, -1.25, z), Vec3::new(0.16, 0.05, 0.08), &indicator);
                        for vent in 0..5 {
                            part(Vec3::new(-0.40 + vent as f32 * 0.18, -1.25, z),
                                Vec3::new(0.09, 0.05, 0.15), &dark);
                        }
                    }
                });

            // Individual hardware components sit directly on the flower.
            let mut box_part = |p: Vec3, size: Vec3, mat: &Handle<StandardMaterial>| {
                body.spawn((Mesh3d(block.clone()), MeshMaterial3d(mat.clone()),
                    Transform::from_translation(p).with_scale(size)));
            };
            // CPU on the left petal: socket, heatsink fins and a central die.
            let cpu = Vec3::new(-4.6875, 2.8125, 0.0);
            box_part(cpu + Vec3::new(0.0, 0.0, 0.22), Vec3::new(2.75, 2.75, 0.25), &dark);
            box_part(cpu + Vec3::new(0.0, 0.0, 0.43), Vec3::new(2.48, 2.48, 0.18), &edge);
            box_part(cpu + Vec3::new(0.0, 0.0, 0.95), Vec3::new(2.25, 2.25, 0.90), &dark);
            for i in 0..9 {
                let offset = (i as f32 - 4.0) * 0.25;
                box_part(cpu + Vec3::new(offset, 0.0, 1.16), Vec3::new(0.07, 2.20, 0.96), &edge);
            }
            box_part(cpu + Vec3::new(0.0, 0.0, 1.67), Vec3::new(1.35, 1.35, 0.16), &edge);

            // RAM on the right petal: physical sticks indicate measured capacity,
            // never the current percentage of use. Unknown capacity shows one.
            let ram = Vec3::new(4.6875, 2.8125, 0.0);
            box_part(ram + Vec3::new(0.0, 0.0, 0.22), Vec3::new(2.8, 2.45, 0.25), &dark);
            box_part(ram + Vec3::new(0.0, 0.0, 0.40), Vec3::new(2.6, 2.2, 0.12), &edge);
            drop(box_part);
            for (i, threshold) in [0, 3, 12, 48].into_iter().enumerate() {
                let x = (i as f32 - 1.5) * 0.60;
                let mut stick = body.spawn((
                    Transform::from_translation(ram + Vec3::new(x, 0.0, 0.0)),
                    if i == 0 { Visibility::Inherited } else { Visibility::Hidden },
                ));
                if i > 0 { stick.insert(ServerCapacityDetail(threshold * 1_073_741_824)); }
                stick.with_children(|parts| {
                    for (p, size, mat) in [
                        (Vec3::new(0.0, 0.0, 1.38), Vec3::new(0.17, 1.9, 1.84), board.clone()),
                        (Vec3::new(-0.10, -0.42, 1.40), Vec3::new(0.045, 0.65, 0.90), dark.clone()),
                        (Vec3::new(-0.10, 0.42, 1.40), Vec3::new(0.045, 0.65, 0.90), dark.clone()),
                        (Vec3::new(0.0, 0.0, 0.51), Vec3::new(0.19, 1.8, 0.09), edge.clone()),
                    ] {
                        parts.spawn((Mesh3d(block.clone()), MeshMaterial3d(mat),
                            Transform::from_translation(p).with_scale(size)));
                    }
                });
            }

            // Disk on the lower petal: a stacked platter assembly, not a usage bar.
            let disk = Vec3::new(0.0, -5.625, 0.0);
            body.spawn((Mesh3d(block.clone()), MeshMaterial3d(dark.clone()),
                Transform::from_translation(disk + Vec3::new(0.0, 0.0, 0.22)).with_scale(Vec3::new(2.8, 2.5, 0.25))));
            for (radius, height, z, material) in [
                (1.22, 0.20, 0.45, edge.clone()),
                (1.16, 0.22, 0.69, disk_metal.clone()),
                (1.16, 0.22, 0.95, edge.clone()),
                (1.16, 0.22, 1.21, disk_metal.clone()),
                (0.34, 0.12, 1.38, edge.clone()),
            ] {
                body.spawn((Mesh3d(cylinder.clone()), MeshMaterial3d(material), Transform {
                    translation: disk + Vec3::new(0.0, 0.0, z), rotation,
                    scale: Vec3::new(radius, height, radius),
                }));
            }
        }).id()
}

pub fn update_server_capacity(
    servers: Query<(&visualizer::component::server::ServerCapacity, &Children), Changed<visualizer::component::server::ServerCapacity>>,
    bodies: Query<&Children, With<ServerVisualBody>>,
    mut details: Query<(&ServerCapacityDetail, &mut Visibility)>,
    mut cabinets: Query<&mut Transform, With<CentralServerCabinet>>,
) {
    for (capacity, children) in &servers {
        for child in children.iter() {
            if let Ok(body_children) = bodies.get(child) {
                for detail in body_children.iter() {
                    if let Ok(mut cabinet) = cabinets.get_mut(detail) {
                        let gib = capacity.ram_total_bytes / 1_073_741_824;
                        cabinet.scale.z = match gib {
                            0..=2 => 0.80,
                            3..=11 => 0.95,
                            12..=47 => 1.05,
                            _ => 1.17,
                        };
                    }
                    if let Ok((threshold, mut visibility)) = details.get_mut(detail) {
                        *visibility = if capacity.ram_total_bytes >= threshold.0 {
                            Visibility::Inherited
                        } else {
                            Visibility::Hidden
                        };
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod server_visual_tests {
    use super::*;
    use crate::visualizer::component::server::ServerCapacity;

    #[test]
    fn server_name_follows_camera_and_background_grows_for_longer_alias() {
        let mut app = App::new();
        app.add_systems(Update, orient_server_names);
        let rotation = Quat::from_rotation_x(-0.48);
        app.world_mut().spawn((Camera3d::default(), Transform::from_rotation(rotation)));
        let billboard = app.world_mut().spawn((ServerNameBillboard, Transform::default())).id();
        let label = app.world_mut().spawn((ServerNameLabel, TextMesh { text: "DB".into(), ..default() }, Transform::default())).id();
        let backdrop = app.world_mut().spawn((ServerNameBackdrop, Transform::default())).id();
        app.world_mut().entity_mut(billboard).add_children(&[label, backdrop]);
        app.update();
        let short_width = app.world().get::<Transform>(backdrop).unwrap().scale.x;
        assert_eq!(app.world().get::<Transform>(billboard).unwrap().rotation, rotation);
        app.world_mut().get_mut::<TextMesh>(label).unwrap().text = "Production Database".into();
        app.update();
        assert!(app.world().get::<Transform>(backdrop).unwrap().scale.x > short_width);
    }

    #[test]
    fn internal_server_has_a_central_cabinet_external_peer_does_not() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<ServerVisuals>()
            .add_systems(Startup, |mut commands: Commands,
                mut meshes: ResMut<Assets<Mesh>>,
                mut materials: ResMut<Assets<StandardMaterial>>,
                mut visuals: ResMut<ServerVisuals>| {
                for external in [false, true] {
                    commands.spawn(Transform::default()).with_children(|parent| {
                        spawn_server_visual(parent, &mut meshes, &mut materials, &mut visuals, external);
                    });
                }
            });
        app.update();
        let world = app.world_mut();
        let mut cabinets = world.query_filtered::<&Children, With<CentralServerCabinet>>();
        let cabinets: Vec<_> = cabinets.iter(world).collect();
        assert_eq!(cabinets.len(), 1);
        assert!(cabinets[0].len() >= 30, "the central cabinet includes its trays and rails");
        assert_eq!(world.resource::<Assets<Mesh>>().len(), 3, "meshes are shared");
    }

    #[test]
    fn capacity_reveals_ram_modules_and_scales_only_the_cabinet() {
        let gib = 1_073_741_824;
        let mut app = App::new();
        app.add_systems(Update, update_server_capacity);
        let root = app.world_mut().spawn(ServerCapacity { ram_total_bytes: gib }).id();
        let body = app.world_mut().spawn((ServerVisualBody, Transform::default())).id();
        let detail = app.world_mut().spawn((ServerCapacityDetail(48 * gib), Visibility::Hidden)).id();
        let cabinet = app.world_mut().spawn((CentralServerCabinet, Transform::default())).id();
        let label = app.world_mut().spawn(Transform::from_xyz(0.0, 3.8, 0.35)).id();
        app.world_mut().entity_mut(body).add_children(&[detail, cabinet]);
        app.world_mut().entity_mut(root).add_children(&[body, label]);
        app.update();
        assert_eq!(*app.world().get::<Visibility>(detail).unwrap(), Visibility::Hidden);
        assert_eq!(app.world().get::<Transform>(cabinet).unwrap().scale.z, 0.80);
        app.world_mut().entity_mut(root).insert(ServerCapacity { ram_total_bytes: 64 * gib });
        app.update();
        assert_eq!(*app.world().get::<Visibility>(detail).unwrap(), Visibility::Inherited);
        assert_eq!(app.world().get::<Transform>(cabinet).unwrap().scale.z, 1.17);
        assert_eq!(app.world().get::<Transform>(body).unwrap().scale, Vec3::ONE);
        assert_eq!(app.world().get::<Transform>(label).unwrap().translation.y, 3.8);
    }
}

/// The selection is an entity rather than an IP, so a removed external server
/// cannot accidentally leave the detail panel pointing at a different server.
#[derive(Resource, Default)]
pub struct SelectedServer(pub Option<Entity>);

pub fn create(
    commands: &mut Commands,
    asset_server: &AssetServer,
    cell: visualizer::component::cell::Cell,
    server: &mut visualizer::component::server::Server,
    materials: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    visuals: &mut ServerVisuals,
) -> Entity {
    server.position = Vec3 {
        x: cell.position.x + 6.3,
        y: cell.position.y - 6.8,
        z: 0.25,
    };

    let mut new_server_component = server.clone();
    let server_entity = commands
        .spawn((
            Transform {
                translation: new_server_component.position,
                scale: Vec3::splat(0.8),
                ..default()
            },
            cell.clone(),
        ))
        .observe(click_handler)
        .id();

    new_server_component.entity = Some(server_entity);

    commands.entity(server_entity).insert(new_server_component);

    commands.entity(server_entity).with_children(|parent| {
        spawn_server_visual(parent, meshes, materials, visuals, server.external);
        let backdrop = meshes.add(Cuboid::new(1.0, 1.15, 0.06));
        let backdrop_material = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(8, 16, 27), unlit: true, ..default()
        });
        parent.spawn((
            ServerNameBillboard,
            Transform::from_translation(if server.external {
                Vec3::new(0.0, 3.8, 1.6)
            } else {
                Vec3::new(0.0, 0.0, 5.1)
            }),
            Visibility::default(),
        )).with_children(|billboard| {
            billboard.spawn((
                ServerNameBackdrop, Mesh3d(backdrop), MeshMaterial3d(backdrop_material),
                Transform::from_xyz(0.0, 0.0, -0.05),
            ));
            billboard.spawn((
                ServerNameLabel,
                TextMesh {
                    text: server.name.clone(),
                    font: asset_server.load("fonts/Fira_Sans/FiraSans-Light.ttf"),
                    ..default()
                },
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb_u8(245, 250, 255), unlit: true, ..default()
                })),
                Text2dShadow {
                    offset: Vec2::new(0.5, -0.5),
                    color: Color::srgba(0.0, 0.0, 0.0, 1.0),
                },
                Transform::from_xyz(0.0, 0.36, 0.02).with_scale(Vec3::splat(0.80)),
            ));
        });
    });

    server_entity
}

/// Keep server names readable while orbiting and size their backing to the name.
pub fn orient_server_names(
    camera: Query<&Transform, (With<Camera3d>, Without<ServerNameBillboard>, Without<ServerNameLabel>, Without<ServerNameBackdrop>)>,
    mut billboards: Query<(&Children, &mut Transform), (With<ServerNameBillboard>, Without<ServerNameLabel>, Without<ServerNameBackdrop>)>,
    mut labels: Query<(&TextMesh, &mut Transform), (With<ServerNameLabel>, Without<ServerNameBillboard>, Without<ServerNameBackdrop>)>,
    mut backdrops: Query<&mut Transform, (With<ServerNameBackdrop>, Without<ServerNameBillboard>, Without<ServerNameLabel>)>,
) {
    let Ok(camera) = camera.single() else { return; };
    for (children, mut transform) in &mut billboards {
        transform.rotation = camera.rotation;
        let width = children.iter().find_map(|child| labels.get_mut(child).ok().map(|(label, _)| {
            (label.text.chars().count() as f32 * 0.45 + 0.6).max(2.4)
        })).unwrap_or(2.4);
        for child in children.iter() {
            if let Ok((_, mut text)) = labels.get_mut(child) {
                text.translation.x = -width / 2.0 + 0.30;
            }
            if let Ok(mut backdrop) = backdrops.get_mut(child) {
                backdrop.scale.x = width;
            }
        }
    }
}

fn click_handler(
    click: On<Pointer<Click>>,
    servers: Query<&visualizer::component::server::Server>,
    mut contexts: EguiContexts,
    session: Res<visualizer::system::workspace_panel::Session>,
    mut selected: ResMut<SelectedServer>,
    mut commands: Commands,
    mut camera_query: Query<
        (
            Entity,
            &mut visualizer::component::world_camera::WorldCamera,
        ),
        With<Camera3d>,
    >,
) {
    if !session.active
        || contexts
            .ctx_mut()
            .is_ok_and(|ctx| ctx.is_pointer_over_egui())
    {
        return;
    }
    let server_entity = click.event_target();
    let Ok(server) = servers.get(server_entity) else {
        return;
    };
    selected.0 = Some(server_entity);
    if click.count >= 2 {
        if let Ok((camera_entity, camera)) = camera_query.single_mut() {
            focus_server(&mut commands, camera_entity, &camera, server.position);
        }
    }
}

fn focus_server(
    commands: &mut Commands,
    camera_entity: Entity,
    camera: &visualizer::component::world_camera::WorldCamera,
    position: Vec3,
) {
    commands
        .entity(camera_entity)
        .insert(visualizer::component::world_camera::Zoom {
            target: position,
            target_distance: 25.0,
            start_focus: camera.focus,
            start_distance: camera.distance,
            elapsed: 0.0,
        });
}

/// Display only values reported by the selected server; external peers are
/// observed through traffic and have no SSH connection or host metrics.
pub fn selected_server_panel(
    mut contexts: EguiContexts,
    session: Res<visualizer::system::workspace_panel::Session>,
    mut selected: ResMut<SelectedServer>,
    history: Res<visualizer::resource::metrics_history::MetricsHistory>,
    mut filter_state: ResMut<visualizer::resource::server_filter_state::ServerFilterState>,
    directory: Res<visualizer::resource::ip_directory::IpDirectory>,
    lookup: Res<visualizer::resource::public_ip_lookup::PublicIpLookup>,
    server_lists: Query<&visualizer::component::servers::Servers>,
    mut terminal_error: Local<Option<(Entity, String)>>,
    mut terminal: ResMut<super::terminal::TerminalModal>,
    servers: Query<(
        &visualizer::component::server::Server,
        Option<&visualizer::component::server::ServerState>,
        Option<&visualizer::component::server::ServerMetrics>,
        Option<&visualizer::component::server::MetricStatus>,
        Option<&visualizer::component::server::CaptureStatus>,
        Option<&visualizer::component::server::ServerCapacity>,
    )>,
    mut commands: Commands,
    camera_query: Query<
        (Entity, &visualizer::component::world_camera::WorldCamera),
        With<Camera3d>,
    >,
) {
    if !session.active {
        selected.0 = None;
        return;
    }
    let Some(entity) = selected.0 else {
        return;
    };
    let Ok((server, state, metrics, metric_status, capture, capacity)) = servers.get(entity) else {
        selected.0 = None;
        return;
    };
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    // egui remembers an Area's previous size. Keep separate layouts for peers
    // and registered servers so a short peer panel does not constrain the next
    // registered server's scroll viewport.
    egui::Area::new(egui::Id::new(("selected_server_details", server.external)))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::LEFT_TOP, [8.0, 54.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(9, 19, 32, 240))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(44, 68, 91)))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 40.0).clamp(180.0, 280.0));
                    let max_height = (ui.ctx().content_rect().height() - 80.0).max(100.0);
                    let min_height = if server.external {
                        0.0
                    } else {
                        (ui.ctx().content_rect().height() * 0.5 - 20.0)
                            .max(0.0)
                            .min(max_height)
                    };
                    // The viewport is sized from its parent before the scroll
                    // contents are laid out, so set the minimum on the parent.
                    ui.set_min_height(min_height);
                    egui::ScrollArea::vertical()
                        .id_salt(("selected_server_scroll", entity))
                        .max_height(max_height)
                        .show(ui, |ui| {
                            if !server.external {
                                ui.set_min_height(min_height);
                            }
                            ui.horizontal(|ui| {
                                ui.heading("Server details");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("×")
                                            .on_hover_text("Close details")
                                            .clicked()
                                        {
                                            selected.0 = None;
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&server.name).strong().size(15.0));
                                if ui.small_button("Copy name").clicked() {
                                    ui.ctx().copy_text(server.name.clone());
                                }
                            });
                            ui.label(
                                egui::RichText::new(if server.external {
                                    "External server"
                                } else {
                                    "Registered server"
                                })
                                .size(11.0)
                                .color(egui::Color32::from_rgb(145, 166, 188)),
                            );
                            ui.add_space(7.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&server.ip).monospace());
                                if ui.small_button("Copy IP").clicked() {
                                    ui.ctx().copy_text(server.ip.clone());
                                }
                            });
                            if !server.external {
                                ui.add_space(6.0);
                                if ui.button("Open SSH terminal")
                                    .on_hover_text("Open an SSH console inside WorldServers.")
                                    .clicked()
                                {
                                    let registered = server_lists.iter()
                                        .flat_map(|list| list.list_original_servers.iter())
                                        .find(|candidate| server.uuid.is_some() && candidate.uuid == server.uuid);
                                    if let Some(registered) = registered {
                                        terminal.open(registered.clone());
                                        *terminal_error = None;
                                    } else {
                                        *terminal_error = Some((entity, "The server's SSH configuration is no longer available.".to_string()));
                                    }
                                }
                                if let Some((_, error)) = terminal_error.as_ref().filter(|(target, _)| *target == entity) {
                                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                                }
                                if let Some(capacity) = capacity {
                                    ui.label(format!("RAM capacity: {:.1} GiB", capacity.ram_total_bytes as f64 / 1_073_741_824.0));
                                } else {
                                    ui.label(egui::RichText::new("RAM capacity: awaiting measurement").size(11.0).color(egui::Color32::GRAY));
                                }
                                let (label, color) = match state {
                                    Some(
                                        visualizer::component::server::ServerState::Connecting,
                                    ) => ("Connecting", egui::Color32::LIGHT_BLUE),
                                    Some(visualizer::component::server::ServerState::Inline) => {
                                        ("SSH test succeeded", egui::Color32::LIGHT_GREEN)
                                    }
                                    Some(visualizer::component::server::ServerState::Error) => {
                                        ("Connection error", egui::Color32::LIGHT_RED)
                                    }
                                    None => ("SSH status unavailable", egui::Color32::GRAY),
                                };
                                ui.colored_label(color, label);
                                ui.separator();
                                ui.label(
                                    egui::RichText::new("TRAFFIC CAPTURE")
                                        .size(10.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(117, 163, 191)),
                                );
                                if let Some(capture) = capture {
                                    capture_direction(ui, "Inbound", &capture.inbound);
                                    capture_direction(ui, "Outbound", &capture.outbound);
                                } else {
                                    ui.label(
                                        egui::RichText::new("Pending")
                                            .size(11.0)
                                            .color(egui::Color32::GRAY),
                                    );
                                }
                                ui.separator();
                                ui.label(
                                    egui::RichText::new("LATEST METRICS")
                                        .size(10.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(117, 163, 191)),
                                );
                                if let Some(metrics) = metrics {
                                    if let Some(age) = metric_status
                                        .and_then(|status| status.last_success)
                                        .and_then(|time| time.elapsed().ok())
                                    {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Last updated {}s ago",
                                                age.as_secs()
                                            ))
                                            .size(11.0)
                                            .color(egui::Color32::GRAY),
                                        );
                                    }
                                    if !matches!(
                                        state,
                                        Some(visualizer::component::server::ServerState::Inline)
                                    ) {
                                        ui.label(
                                            egui::RichText::new(
                                                "Last received values; they may be out of date.",
                                            )
                                            .size(11.0)
                                            .color(egui::Color32::GRAY),
                                        );
                                    }
                                    egui::Grid::new("selected_server_metrics")
                                        .spacing([20.0, 3.0])
                                        .show(ui, |ui| {
                                            for (label, value) in [
                                                ("CPU", metrics.cpu),
                                                ("Memory", metrics.ram),
                                                ("Disk (/)", metrics.disk),
                                            ] {
                                                ui.label(label);
                                                ui.label(format!("{:.1}%", value * 100.0));
                                                ui.end_row();
                                            }
                                        });
                                } else {
                                    ui.label(
                                        egui::RichText::new("No metrics available yet")
                                            .size(11.0)
                                            .color(egui::Color32::GRAY),
                                    );
                                }
                                if let Some(error) =
                                    metric_status.and_then(|status| status.error.as_deref())
                                {
                                    ui.colored_label(
                                        egui::Color32::LIGHT_RED,
                                        format!("Metrics unavailable: {error}"),
                                    );
                                }
                                if let Some(uuid) = server.uuid {
                                    metrics_history_ui(ui, &history, uuid);
                                }
                            } else {
                                ui.add_space(6.0);
                                let alias = directory.alias(&server.ip);
                                if alias.is_none() {
                                    if let Some(info) = lookup.info(&server.ip) {
                                        ui.separator();
                                        ui.label(egui::RichText::new("PUBLIC NETWORK REGISTRATION").size(10.0).strong()
                                            .color(egui::Color32::from_rgb(117, 163, 191)));
                                        if let Some(organization) = &info.organization { ui.label(format!("Network: {organization}")); }
                                        if let Some(country) = &info.country { ui.label(format!("Registered country: {country}")); }
                                        ui.label(egui::RichText::new("Source: RIPEstat. Registration may differ from the host's identity or location.")
                                            .size(10.0).color(egui::Color32::GRAY));
                                        ui.add_space(5.0);
                                    }
                                }
                                if ui.button(if alias.is_some() { "Edit alias" } else { "Add alias" })
                                    .on_hover_text("Manage the alias shared by all profiles")
                                    .clicked()
                                {
                                    filter_state.edit_existing_alias(&server.ip, alias);
                                }
                                ui.add_space(4.0);
                                ui.label(
                            egui::RichText::new(
                                "Observed in network traffic; SSH and metrics are unavailable.",
                            )
                            .size(11.0)
                            .color(egui::Color32::from_rgb(145, 166, 188)),
                        );
                            }
                            ui.add_space(8.0);
                            if ui.button("Center on server").clicked() {
                                if let Ok((camera_entity, camera)) = camera_query.single() {
                                    focus_server(
                                        &mut commands,
                                        camera_entity,
                                        camera,
                                        server.position,
                                    );
                                }
                            }
                        });
                });
        });
}

fn capture_direction(
    ui: &mut egui::Ui,
    label: &str,
    state: &visualizer::component::server::CaptureDirection,
) {
    use visualizer::component::server::CaptureDirection;
    let (value, color) = match state {
        CaptureDirection::Connecting => ("Starting".to_string(), egui::Color32::LIGHT_BLUE),
        CaptureDirection::Active => ("Active".to_string(), egui::Color32::LIGHT_GREEN),
        CaptureDirection::Error(error) => (format!("Error: {error}"), egui::Color32::LIGHT_RED),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{label}:"));
        ui.colored_label(color, value);
    });
}

fn metrics_history_ui(
    ui: &mut egui::Ui,
    history: &visualizer::resource::metrics_history::MetricsHistory,
    uuid: uuid::Uuid,
) {
    ui.separator();
    ui.collapsing("Metric history", |ui| {
        ui.label(egui::RichText::new("In memory for this session; oldest to newest. Gaps indicate failed readings.")
            .size(10.0).color(egui::Color32::GRAY));
        let samples: Vec<_> = history.samples(uuid).collect();
        if samples.is_empty() { ui.label("No valid readings yet"); }
        else {
            sparkline(ui, "CPU", &samples, |s| s.cpu, egui::Color32::from_rgb(90, 165, 240));
            sparkline(ui, "Memory", &samples, |s| s.ram, egui::Color32::from_rgb(82, 205, 160));
            sparkline(ui, "Disk", &samples, |s| s.disk, egui::Color32::from_rgb(230, 170, 80));
            ui.label(egui::RichText::new(format!("{} / 120 readings", samples.len())).size(10.0).color(egui::Color32::GRAY));
            if let Some(age) = samples.last().and_then(|sample| sample.at.elapsed().ok()) {
                ui.label(egui::RichText::new(format!("Latest sample: {}s ago", age.as_secs()))
                    .size(10.0).color(egui::Color32::GRAY));
            }
        }
    });
}

fn sparkline(
    ui: &mut egui::Ui,
    label: &str,
    samples: &[&visualizer::resource::metrics_history::Sample],
    get: impl Fn(&visualizer::resource::metrics_history::Sample) -> f32,
    color: egui::Color32,
) {
    ui.label(egui::RichText::new(label).size(11.0));
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, egui::Color32::from_rgb(5, 12, 22));
    let x_step = rect.width() / samples.len().saturating_sub(1).max(1) as f32;
    let point = |index: usize, sample: &visualizer::resource::metrics_history::Sample| {
        egui::pos2(
            rect.left() + index as f32 * x_step,
            rect.bottom() - get(sample) * rect.height(),
        )
    };
    for (index, pair) in samples.windows(2).enumerate() {
        if pair[0].same_segment(pair[1]) {
            painter.line_segment(
                [point(index, pair[0]), point(index + 1, pair[1])],
                egui::Stroke::new(1.5, color),
            );
        }
    }
    for (index, sample) in samples.iter().enumerate() {
        painter.circle_filled(point(index, sample), 1.5, color);
    }
}
