use bevy::{
    input::mouse::{
        AccumulatedMouseMotion,
        AccumulatedMouseScroll,
        MouseScrollUnit,
    },
    prelude::*,
};
use bevy_egui::{EguiContexts, egui};

use crate::visualizer;

#[derive(Resource, Default)]
pub struct FrameAllRequest(pub bool);

fn scene_frame(positions: impl Iterator<Item = Vec3>, aspect: f32) -> Option<(Vec3, f32)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut found = false;
    for position in positions {
        min = min.min(position);
        max = max.max(position);
        found = true;
    }
    if !found { return None; }
    let focus = (min + max) * 0.5;
    // Account for the server models around each position and the default perspective camera.
    let half_height = ((max.y - min.y) * 0.5 + 12.0)
        .max(((max.x - min.x) * 0.5 + 12.0) / aspect.max(0.1));
    Some((focus, (half_height / (std::f32::consts::FRAC_PI_8).tan()).clamp(25.0, 600.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_centers_servers_and_accounts_for_narrow_windows() {
        let positions = [Vec3::new(-20.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 0.0)];
        let (focus, wide) = scene_frame(positions.into_iter(), 2.0).unwrap();
        let (_, narrow) = scene_frame(positions.into_iter(), 0.5).unwrap();
        assert_eq!(focus, Vec3::ZERO);
        assert!(narrow > wide);
        assert!(scene_frame(std::iter::empty(), 1.0).is_none());
    }

    #[test]
    fn centering_preserves_camera_rotation_during_and_after_animation() {
        use std::time::Duration;
        use visualizer::component::world_camera::{WorldCamera, Zoom};

        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<visualizer::resource::camera::LastPosition>()
            .add_systems(Update, zoom);
        let mut camera = WorldCamera::new(Vec3::ZERO, 65.0);
        camera.yaw = 0.31;
        camera.pitch = -0.48;
        let entity = app.world_mut().spawn((
            Camera3d::default(), Transform::default(), camera,
            Zoom { target: Vec3::new(10.0, 5.0, 0.0), target_distance: 25.0,
                start_focus: Vec3::ZERO, start_distance: 65.0, elapsed: 0.0 },
        )).id();

        for _ in 0..2 {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(750));
            app.update();
            let camera = app.world().get::<WorldCamera>(entity).unwrap();
            assert_eq!((camera.yaw, camera.pitch), (0.31, -0.48));
            let transform = app.world().get::<Transform>(entity).unwrap();
            let direction = (transform.translation - camera.focus).normalize();
            let expected = Vec3::new(camera.pitch.cos() * camera.yaw.sin(), camera.pitch.sin(),
                camera.pitch.cos() * camera.yaw.cos());
            assert!(direction.distance(expected) < 0.0001);
        }
        assert!(app.world().get::<Zoom>(entity).is_none());
        assert_eq!(app.world().get::<WorldCamera>(entity).unwrap().focus, Vec3::new(10.0, 5.0, 0.0));
    }
}

pub fn update_world_camera(
    mut contexts: EguiContexts,
    mut commands: Commands,
    camera_last_position: ResMut<visualizer::resource::camera::LastPosition>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut frame_all: ResMut<FrameAllRequest>,
    servers: Query<&visualizer::component::server::Server>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut camera_query: Query<
        (Entity, &mut Transform, &mut visualizer::component::world_camera::WorldCamera),
        (With<Camera3d>, Without<visualizer::component::world_camera::Zoom>),
    >,
) {
    let Ok((entity_camera, mut transform, mut camera)) = camera_query.single_mut() else {
        return;
    };

    let Ok(ctx) = contexts.ctx_mut() else { return; };
    let keyboard_frame = !ctx.egui_wants_keyboard_input() &&
        (keyboard_input.just_pressed(KeyCode::Numpad0) || keyboard_input.just_pressed(KeyCode::Digit0));
    if frame_all.0 || keyboard_frame {
        frame_all.0 = false;
        let aspect = windows.single().map(|window| window.width() / window.height().max(1.0)).unwrap_or(1.0);
        if let Some((target, target_distance)) = scene_frame(servers.iter().map(|server| server.position), aspect) {
            commands.entity(entity_camera).insert(visualizer::component::world_camera::Zoom {
                target, target_distance, start_focus: camera.focus, start_distance: camera.distance, elapsed: 0.0,
            });
        }
        return;
    }

    // Si el puntero está sobre cualquier área egui, no tocar la cámara
    if ctx.is_pointer_over_egui() {
        return;
    }

    let delta = mouse_motion.delta;

    // Reestablecer posicion anterior a zoom
    if !ctx.egui_wants_keyboard_input() && keyboard_input.pressed(KeyCode::Escape) && camera_last_position.position != Vec3::ZERO{

        commands.entity(entity_camera).insert(
            visualizer::component::world_camera::Zoom{
                target: camera_last_position.position,
                target_distance: camera_last_position.distance,
                start_focus: camera.focus,
                start_distance: camera.distance,
                elapsed: 0.0,
            }
        );
        return;
    }

    // BOTÓN DERECHO Girar
    if mouse_buttons.pressed(MouseButton::Right) {
        camera.yaw -= delta.x * camera.rotate_sensitivity;
        camera.pitch -= delta.y * camera.rotate_sensitivity;
        // Evitar voltear completamente la cámara
        camera.pitch = camera.pitch.clamp(-1.45, 1.45);
    }

    // BOTÓN IZQUIERDO Arrastrar
    if mouse_buttons.pressed(MouseButton::Left) {
        let right = transform.rotation * Vec3::X;
        let up = transform.rotation * Vec3::Y;

        // Pan proporcional a la distancia.
        let scale = camera.distance * camera.pan_sensitivity;
        camera.focus += (-right * delta.x + up * delta.y) * scale;
    }

    // RUEDA zoom
    let mut zoom = match mouse_scroll.unit {
        MouseScrollUnit::Line => mouse_scroll.delta.y,
        MouseScrollUnit::Pixel => mouse_scroll.delta.y * 0.02,
    };

    if !ctx.egui_wants_keyboard_input() {
        if keyboard_input.pressed(KeyCode::Equal) || keyboard_input.pressed(KeyCode::NumpadAdd) {
            zoom += 0.2;
        }
        if keyboard_input.pressed(KeyCode::Minus) || keyboard_input.pressed(KeyCode::NumpadSubtract) {
            zoom -= 0.2;
        }
    }

    if zoom != 0.0 {
        camera.distance *=
            (-zoom * camera.zoom_sensitivity).exp();

        camera.distance = camera.distance.clamp(
            camera.min_distance,
            camera.max_distance,
        );
    }
    
    // CALCULAR POSICIÓN
    let cos_pitch = camera.pitch.cos();

    let offset = Vec3::new(
        camera.distance * cos_pitch * camera.yaw.sin(),
        camera.distance * camera.pitch.sin(),
        camera.distance * cos_pitch * camera.yaw.cos(),
    );

    transform.translation = camera.focus + offset;
    transform.look_at(camera.focus, Vec3::Y);

}


pub fn camera_controls_help(
    mut contexts: EguiContexts,
    mut frame_all: ResMut<FrameAllRequest>,
    session: Res<crate::visualizer::system::workspace_panel::Session>,
) {
    if !session.active { return; }
    let Ok(ctx) = contexts.ctx_mut() else { return; };

    egui::Area::new("camera_controls_help".into())
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::LEFT_BOTTOM, [8.0, -8.0])
        .show(ctx, |ui| {
            egui::Frame::window(ui.style())
                .fill(egui::Color32::from_rgba_premultiplied(5, 10, 18, 210))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    let key_color = egui::Color32::from_rgb(47, 128, 237);
                    let text_color = egui::Color32::from_rgb(180, 190, 205);

                    let key = |text: &str| {
                        egui::RichText::new(text)
                            .color(key_color)
                            .strong()
                            .monospace()
                            .size(10.0)
                    };

                    let text = |text: &str| {
                        egui::RichText::new(text)
                            .color(text_color)
                            .size(10.0)
                    };

                    ui.horizontal(|ui| {
                        ui.label(key("Scroll | +/-"));
                        ui.label(text("Zoom"));

                        ui.separator();

                        ui.label(key("L-Drag"));
                        ui.label(text("Move"));

                        ui.separator();

                        ui.label(key("R-Drag"));
                        ui.label(text("Rotate"));

                        ui.separator();

                        ui.label(key("0"));
                        if ui.small_button("Fit all").on_hover_text("Show all servers").clicked() {
                            frame_all.0 = true;
                        }

                        ui.separator();

                        ui.label(key("Clic"));
                        ui.label(text("Select"));

                        ui.separator();

                        ui.label(key("2Clic"));
                        ui.label(text("Center"));
                    });
                });
        });
}


pub fn zoom(
    mut commands: Commands,
    mut camera_last_position: ResMut<visualizer::resource::camera::LastPosition>,
    time: Res<Time>,
    mut camera_query: Query<(
            Entity, &mut visualizer::component::world_camera::WorldCamera,
            &mut Transform, 
            &mut visualizer::component::world_camera::Zoom
        ),With<Camera3d>,
    >,
) {
    let Ok((camera_entity, mut camera, mut transform, mut zoom)) = camera_query.single_mut() else {
        return;
    };

    if zoom.elapsed == 0.0 {
        camera_last_position.position= zoom.start_focus;
        camera_last_position.distance= zoom.start_distance;
    }
    let duration = 1.5; // segundos, fijo para todos

    zoom.elapsed += time.delta_secs();
    let t = (zoom.elapsed / duration).clamp(0.0, 1.0);

    // Suavizado (smoothstep)
    let eased = t * t * (3.0 - 2.0 * t);

    camera.focus = zoom.start_focus.lerp(zoom.target, eased);
    camera.distance = zoom.start_distance.lerp(zoom.target_distance, eased);
    // Posición orbital
    let cos_pitch = camera.pitch.cos();
    let offset = Vec3::new(
        camera.distance * cos_pitch * camera.yaw.sin(),
        camera.distance * camera.pitch.sin(),
        camera.distance * cos_pitch * camera.yaw.cos(),
    );
    transform.translation = camera.focus + offset;
    transform.look_at(camera.focus, Vec3::Y);

    if t >= 1.0 {
        commands.entity(camera_entity).remove::<visualizer::component::world_camera::Zoom>();
    }

}
