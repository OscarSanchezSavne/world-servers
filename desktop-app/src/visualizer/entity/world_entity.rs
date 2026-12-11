use bevy::{camera::Exposure, core_pipeline::tonemapping::Tonemapping, prelude::*, render::view::{ColorGrading, ColorGradingGlobal}};

use crate::visualizer;

pub fn create(
    mut commands: Commands,
) {
    // Fondo de la escena
    commands.insert_resource(ClearColor(Color::srgb_u8(0x08, 0x11, 0x1D)));

    // Cámara
    let focus = Vec3::new(47.1, -25.0, 0.0);
    let distance = 65.0;
    let camera = visualizer::component::world_camera::WorldCamera::new(focus, distance);
    let offset = Vec3::new(
        distance * camera.pitch.cos() * camera.yaw.sin(),
        distance * camera.pitch.sin(),
        distance * camera.pitch.cos() * camera.yaw.cos(),
    );

    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(focus + offset)
        .looking_at(focus, Vec3::Y),
        camera,
        Tonemapping::KhronosPbrNeutral,
        ColorGrading {
            global: ColorGradingGlobal { post_saturation: 1.05, ..default() },
            ..default()
        },
        Exposure { ev100: 9.5 },
    ));


    commands.insert_resource(
        GlobalAmbientLight {
            color: Color::srgb_u8(0xD0, 0xDC, 0xEE),
            brightness: 180.0,
            ..default()
        }
    );

    // The floor is in XY and Z is up, so the main light points down -Z.
    commands.spawn((
        DirectionalLight {
            illuminance: 4500.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(
            Quat::from_euler(EulerRot::XYZ, -0.20, -0.15, 0.0)
        ),
    ));

}
