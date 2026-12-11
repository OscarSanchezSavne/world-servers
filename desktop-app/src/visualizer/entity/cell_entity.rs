use bevy::prelude::*;
use bevy_egui::EguiContexts;

use crate::visualizer;

// The existing grid, traffic paths and server placement use these centers.
const CENTERS: [(f32, f32); 7] = [
    (6.30, -6.75),
    (2.55, -9.00), (10.05, -9.00), (10.05, -4.50),
    (6.30, -2.25), (2.55, -4.50), (6.30, -11.25),
];

fn hexagons(radius: f32, depth: f32, centers: &[(f32, f32)]) -> Mesh {
    let hex = Mesh::from(Extrusion::new(RegularPolygon::new(radius, 6), depth));
    let rotation = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_6);
    let transformed = |&(x, y): &(f32, f32)| {
        hex.clone().transformed_by(Transform::from_xyz(x, y, 0.0).with_rotation(rotation))
    };
    let mut result = transformed(&centers[0]);
    for center in &centers[1..] {
        result.merge(&transformed(center)).expect("identical hexagon mesh attributes");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flower_mesh_preserves_grid_footprint_and_seven_tiles() {
        let flower = hexagons(2.48, 0.14, &CENTERS);
        let one = hexagons(2.48, 0.14, &CENTERS[..1]);
        let vertices = flower.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let single = one.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        assert_eq!(vertices.len(), single.len() * 7);
        let min_x = vertices.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
        let max_x = vertices.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y = vertices.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
        let max_y = vertices.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x - 0.07).abs() < 0.02 && (max_x - 12.53).abs() < 0.02);
        assert!((min_y + 13.40).abs() < 0.03 && (max_y + 0.10).abs() < 0.03);
    }
}

/// Shared geometry and materials for every seven-cell platform. Keeping these
/// handles outside the individual entities avoids rebuilding meshes for large
/// grids or when the grid expands.
pub(crate) struct CellVisuals {
    border: Handle<Mesh>,
    outer_surface: Handle<Mesh>,
    center_surface: Handle<Mesh>,
    border_material: Handle<StandardMaterial>,
    surface_material: Handle<StandardMaterial>,
    center_material: Handle<StandardMaterial>,
}

impl CellVisuals {
    pub(crate) fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            border: meshes.add(hexagons(2.48, 0.14, &CENTERS)),
            outer_surface: meshes.add(hexagons(2.34, 0.08, &CENTERS[1..])),
            center_surface: meshes.add(hexagons(2.34, 0.08, &CENTERS[..1])),
            border_material: materials.add(StandardMaterial {
                base_color: Color::srgb_u8(0x31, 0x49, 0x62),
                metallic: 0.55,
                perceptual_roughness: 0.48,
                ..default()
            }),
            surface_material: materials.add(StandardMaterial {
                base_color: Color::srgb_u8(0x12, 0x22, 0x34),
                metallic: 0.2,
                perceptual_roughness: 0.78,
                ..default()
            }),
            center_material: materials.add(StandardMaterial {
                base_color: Color::srgb_u8(0x12, 0x2d, 0x42),
                metallic: 0.3,
                perceptual_roughness: 0.7,
                ..default()
            }),
        }
    }
}

pub(crate) fn create(
    commands: &mut Commands,
    visuals: &CellVisuals,
    cell: visualizer::component::cell::Cell
)->Entity
{
    let mut new_cell_component= cell.clone();
    let entity= commands.spawn((
        Visibility::default(),
        Transform {
            translation: cell.position,
            scale: Vec3::splat(1.0),
            ..default()
        },
    )).observe(click_handler).id();
    
    new_cell_component.entity= Some(entity);
    commands.entity(entity).insert(new_cell_component);

    // Each named node contains one shared, combined mesh. Connection changes
    // recolor all seven borders without changing the inset floors.
    commands.entity(entity).with_children(|root| {
        root.spawn((Name::new("internal_border"), Transform::default(), Visibility::default()))
            .with_children(|node| { node.spawn((Mesh3d(visuals.border.clone()), MeshMaterial3d(visuals.border_material.clone()))); });
        root.spawn((Name::new("internal_floor"), Transform::default(), Visibility::default()))
            .with_children(|node| { node.spawn((Mesh3d(visuals.center_surface.clone()), MeshMaterial3d(visuals.center_material.clone()), Transform::from_xyz(0.0, 0.0, 0.10))); });
        root.spawn((Name::new("external_floor"), Transform::default(), Visibility::default()))
            .with_children(|node| { node.spawn((Mesh3d(visuals.outer_surface.clone()), MeshMaterial3d(visuals.surface_material.clone()), Transform::from_xyz(0.0, 0.0, 0.10))); });
    });

    entity
}

fn click_handler(
    click: On<Pointer<Click>>,
    cells: Query<&visualizer::component::cell::Cell>,
    servers: Query<(Entity, &visualizer::component::server::Server)>,
    mut selected: ResMut<visualizer::entity::server_entity::SelectedServer>,
    session: Res<visualizer::system::workspace_panel::Session>,
    mut contexts: EguiContexts,
    mut commands: Commands,
    mut camera_query: Query<
        (Entity, &mut visualizer::component::world_camera::WorldCamera),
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

    // The picked mesh is a child of the cell; use the observer target after
    // propagation, rather than the original mesh entity.
    let cell_entity = click.event_target();
    let Ok(cell) = cells.get(cell_entity) else {
        return;
    };

    if let Some((entity, _)) = servers.iter().find(|(_, server)| {
        server.entity_cell == Some(cell_entity)
    }) {
        selected.0 = Some(entity);
    }

    if click.count >= 2 {
        let Ok((entity_camera, camera)) = camera_query.single_mut() else {
            return;
        };
        commands.entity(entity_camera).insert(
            visualizer::component::world_camera::Zoom {
                target: Vec3 { x: cell.position.x + 5.0, y: cell.position.y - 6.0, z: cell.position.z },
                target_distance: 25.0,
                start_focus: camera.focus,
                start_distance: camera.distance,
                elapsed: 0.0,
            },
        );
    }
}
