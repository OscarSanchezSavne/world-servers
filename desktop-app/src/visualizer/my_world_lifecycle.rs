use bevy::{DefaultPlugins, app::{App, Update}, ecs::system::Commands, state::app::AppExtStates};
use bevy_egui::EguiPrimaryContextPass;

use bevy::prelude::*;
use bevy_fontmesh::FontMeshPlugin;
use crate::visualizer;

pub fn big_bang() {
    App::new()
        .add_systems(Update, visualizer::system::camera_system::update_world_camera)
        .add_systems(Update, visualizer::system::camera_system::zoom)
        .add_systems(EguiPrimaryContextPass, visualizer::system::camera_system::camera_controls_help)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "WorldServers".into(),
                name: Some("worldservers".into()),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(bevy_egui::EguiPlugin::default())
        .add_plugins(bevy::picking::mesh_picking::MeshPickingPlugin)
        .add_plugins(FontMeshPlugin::<StandardMaterial>::default())
        .insert_state(visualizer::data::world_data::WorldState::Start)
        .init_resource::<visualizer::system::workspace_panel::Session>()
        .init_resource::<visualizer::system::workspace_panel::DirectSessionCleanup>()
        .init_resource::<visualizer::system::package_data_system::ExternalActivity>()
        .init_resource::<visualizer::resource::ip_directory::IpDirectory>()
        .init_resource::<visualizer::resource::public_ip_lookup::PublicIpLookup>()
        .init_resource::<visualizer::system::camera_system::FrameAllRequest>()
        .init_resource::<visualizer::system::server_system::CaptureEvents>()
        .init_resource::<visualizer::entity::server_entity::SelectedServer>()
        .init_resource::<visualizer::entity::terminal::TerminalModal>()
        .init_resource::<visualizer::entity::server_entity::ServerVisuals>()
        .init_resource::<visualizer::resource::metrics_history::MetricsHistory>()

        .add_systems(Startup, (
            setup_resources,
            maximize_primary_window,
            visualizer::entity::world_entity::create,
            visualizer::system::welcome_demo::setup,
        ))
        .add_systems(Update, visualizer::system::grid_system::build)
        .add_systems(Update, set_primary_window_icon)
        
        .add_systems(Update, visualizer::system::package_data_system::remove_registered_external_servers
            .before(visualizer::system::server_system::create))
        .add_systems(Update, visualizer::system::server_system::create)
        .add_systems(Update, visualizer::system::server_system::refresh_external_aliases)
        .add_systems(Update, visualizer::resource::public_ip_lookup::update_public_ip_lookup)
        .add_systems(EguiPrimaryContextPass, visualizer::system::log_system::update)
        .add_systems(EguiPrimaryContextPass, visualizer::system::panel_server_filters::update)
        .add_systems(EguiPrimaryContextPass, visualizer::system::workspace_panel::update)
        .add_systems(EguiPrimaryContextPass, (visualizer::entity::server_entity::selected_server_panel, visualizer::entity::terminal::terminal_modal).chain())

        .add_systems(Update, visualizer::system::server_system::connect)
        .add_systems(Update, visualizer::system::log_system::handle_server_ssh_messages)


        .add_systems(Update, visualizer::system::server_system::refresh_connection_state)
        .add_systems(Update, visualizer::system::grid_system::add_color_by_server_type)
        .add_systems(Update, visualizer::system::grid_system::pulse_cells)
        .add_systems(Update, visualizer::system::server_system::attach_cell_entity)
        .add_systems(Update, (visualizer::system::server_system::capture_traffic, visualizer::system::server_system::receive_capture_events).chain())
        .add_systems(Update, visualizer::system::server_system::start_capture_metrics)
        .add_systems(Update, (visualizer::system::server_system::get_metrics_first, visualizer::system::server_system::get_metrics).chain())
        .add_systems(Update, visualizer::system::server_system::receive_metrics)
        .add_systems(Update, visualizer::system::server_system::update_metrics)
        .add_systems(Update, visualizer::system::server_system::orient_metric_labels
            .after(visualizer::system::camera_system::update_world_camera)
            .after(visualizer::system::camera_system::zoom))
        .add_systems(Update, visualizer::entity::server_entity::orient_server_names
            .after(visualizer::system::camera_system::update_world_camera)
            .after(visualizer::system::camera_system::zoom))
        .add_systems(Update, visualizer::entity::server_entity::update_server_capacity)
        .add_systems(Update, (
            visualizer::system::package_data_system::listen,
            visualizer::system::package_data_system::spawn_packages,
            visualizer::system::package_data_system::remove_inactive_external_servers,
        ).chain())
        .add_systems(Update, visualizer::system::package_data_system::move_packages)
        .add_systems(Update, visualizer::system::welcome_demo::animate)
        
        .add_systems(Update, visualizer::system::toaster_system::show)
        .init_non_send::<visualizer::system::workspace_panel::WorkspacePanel>()
        .run();
    
}

// Embed the same icon used by the Linux application bundle so it also works when
// the executable is started from another directory or outside that bundle.
const APP_ICON: &[u8] = include_bytes!("../../AppDir/usr/share/icons/hicolor/256x256/apps/worldservers.png");

#[cfg(test)]
mod tests {
    use super::APP_ICON;

    #[test]
    fn bundled_window_icon_decodes_for_winit() {
        let icon = image::load_from_memory(APP_ICON).unwrap().into_rgba8();
        assert_eq!(icon.dimensions(), (256, 256));
        let (width, height) = icon.dimensions();
        assert!(winit::window::Icon::from_rgba(icon.into_raw(), width, height).is_ok());
    }
}

fn set_primary_window_icon(
    _main_thread: bevy::ecs::system::NonSendMarker,
    windows: Query<Entity, With<bevy::window::PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok(entity) = windows.single() else {
        return;
    };
    bevy::winit::WINIT_WINDOWS.with(|windows| {
        let windows = windows.borrow();
        let Some(window) = windows.get_window(entity) else {
            return;
        };
        match image::load_from_memory(APP_ICON)
            .map(|image| image.into_rgba8())
            .map_err(|err| err.to_string())
            .and_then(|image| {
                let (width, height) = image.dimensions();
                winit::window::Icon::from_rgba(image.into_raw(), width, height)
                    .map_err(|err| err.to_string())
            }) {
            Ok(icon) => window.set_window_icon(Some(icon)),
            Err(err) => bevy::log::warn!("Could not load WorldServers window icon: {err}"),
        }
        *done = true;
    });
}

fn maximize_primary_window(mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    if let Ok(mut window) = windows.single_mut() {
        window.set_maximized(true);
    }
}

fn setup_resources(
    mut commands: Commands,
) {
    commands.insert_resource(visualizer::resource::log_buffer::LogBuffer::default());
    commands.insert_resource(visualizer::resource::package_data_queue::PackageDataQueue::default());
    commands.insert_resource(visualizer::resource::server_filter_state::ServerFilterState::default());
    commands.insert_resource(visualizer::resource::camera::LastPosition::default());
    commands.insert_resource(visualizer::resource::toaster::Toaster::default());
    commands.spawn(visualizer::component::grid::Grid::create());
    let open_profile = std::env::args().any(|arg| arg == "--open-profile");
    commands.spawn(if open_profile {
        visualizer::component::servers::Servers::create()
    } else {
        visualizer::component::servers::Servers::empty()
    });
    commands.insert_resource(visualizer::resource::server_metrics_run_timer::ServerMetricsRunTimer::default());
    
}
