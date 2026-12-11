use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::core::server::manager::Server;
use crate::ui::windows::{
    utilities::views::confirm_view,
    workspace::{views::{modal_server_form_view, modal_test_server_connection}, workspace_window::WorkspaceWindow},
};

#[derive(Resource)]
pub struct Session { pub active: bool, pub direct: bool }

#[derive(Resource, Default)]
pub struct DirectSessionCleanup;

impl Drop for DirectSessionCleanup {
    fn drop(&mut self) {
        if let Some(path) = crate::core::system::setup::active_profile() {
            if path.extension().is_none() && path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".session-")) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self {
            active: std::env::args().any(|arg| arg == "--open-profile"),
            direct: std::env::args().any(|arg| arg == "--direct-session"),
        }
    }
}

impl Session {
    fn is_direct(&self) -> bool {
        self.direct && crate::core::system::setup::active_profile()
            .as_deref().is_some_and(is_temporary_session)
    }
}

fn is_temporary_session(path: &std::path::Path) -> bool {
    path.extension().is_none()
        && path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".session-"))
}

#[derive(Default)]
pub struct WorkspacePanel {
    workspace: Option<WorkspaceWindow>,
    branding: Option<BrandingTextures>,
    show_servers: bool,
    show_import: bool,
    import_error: Option<String>,
    show_save: bool,
    profile_name: String,
    save_error: Option<String>,
    pending_profile: Option<std::path::PathBuf>,
    profile_after_save: Option<std::path::PathBuf>,
    confirm_return: bool,
    return_after_save: bool,
    delete_profile: Option<std::path::PathBuf>,
    delete_error: Option<String>,
    export_secrets: bool,
    transfer_message: Option<String>,
    transfer_error: Option<String>,
    dismissed_capture_warnings: std::collections::HashSet<uuid::Uuid>,
}

struct BrandingTextures {
    isotipo: Option<egui::TextureHandle>,
    logotipo: Option<egui::TextureHandle>,
}

fn decode_brand_image(bytes: &[u8]) -> Result<egui::ColorImage, image::ImageError> {
    let rgba = image::load_from_memory(bytes)?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn load_brand_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    decode_brand_image(bytes).ok().map(|image| ctx.load_texture(name, image, egui::TextureOptions::LINEAR))
}

fn reload_session(session: &Session) -> ! {
    let path = crate::core::system::setup::active_profile();
    let Some(path) = path.as_deref().and_then(|p| p.to_str()) else {
        crate::core::process::relaunch_current_process(&["--open-profile"]);
    };
    if session.is_direct() {
        crate::core::process::relaunch_current_process(&["--open-profile", "--direct-session", "--active-profile", path]);
    }
    crate::core::process::relaunch_current_process(&["--open-profile", "--active-profile", path]);
}

fn return_to_menu(discard_direct_session: bool) -> ! {
    if discard_direct_session {
        if let Some(path) = crate::core::system::setup::active_profile() {
            if is_temporary_session(&path) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    crate::core::process::relaunch_current_process(&[]);
}

fn add_servers_to_session(
    servers: &mut Query<&mut crate::visualizer::component::servers::Servers>,
    updated: &[Server],
) -> bool {
    servers.single_mut().is_ok_and(|mut list| list.add_registered_servers(updated))
}

enum ProfileAction {
    Open(std::path::PathBuf),
    Delete(std::path::PathBuf),
    Export(std::path::PathBuf),
}

fn profile_list(ui: &mut egui::Ui, allow_delete: bool) -> Option<ProfileAction> {
    let config_dir = crate::core::system::setup::config_path("".into());
    let default_path = config_dir.join("servers.toml");
    let mut selected = None;
    match std::fs::read_dir(config_dir) {
        Ok(entries) => {
            let mut profiles: Vec<_> = entries.filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("toml")))
                .collect();
            profiles.sort_by_key(|path| (path != &default_path, path.clone()));
            if profiles.is_empty() {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(17, 29, 45))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new("No profiles yet").color(egui::Color32::from_rgb(211, 224, 238)).strong());
                        ui.add_space(3.0);
                        ui.label(egui::RichText::new("Connect to a server to get started.").color(egui::Color32::from_rgb(148, 166, 188)).size(12.0));
                    });
            } else {
                egui::ScrollArea::vertical().max_height(5.0 * 50.0)
                    .auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        for path in profiles {
                            let label = if path == default_path {
                                "Default".to_string()
                            } else {
                                path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
                            };
                            let button = egui::Button::new(egui::RichText::new(label).size(14.0).color(egui::Color32::from_rgb(226, 236, 247)))
                                .fill(egui::Color32::from_rgb(20, 36, 55))
                                .corner_radius(8);
                            ui.horizontal(|ui| {
                                let actions_width = if allow_delete { 2.0 * (42.0 + ui.spacing().item_spacing.x) } else { 0.0 };
                                let width = (ui.available_width() - actions_width).max(0.0);
                                if ui.add_sized([width, 42.0], button).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    selected = Some(ProfileAction::Open(path.clone()));
                                }
                                if allow_delete {
                                    let response = ui.add_sized([42.0, 42.0], egui::Button::new("")
                                        .fill(egui::Color32::from_rgb(20, 44, 63)).corner_radius(8))
                                        .on_hover_text("Export profile")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Export profile"));
                                    let center = response.rect.center();
                                    let stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(151, 204, 231));
                                    let painter = ui.painter();
                                    for (a, b) in [
                                        ((0.0, -8.0), (0.0, 3.0)),
                                        ((0.0, -8.0), (-4.0, -4.0)),
                                        ((0.0, -8.0), (4.0, -4.0)),
                                        ((-7.0, 1.0), (-7.0, 7.0)),
                                        ((-7.0, 7.0), (7.0, 7.0)),
                                        ((7.0, 7.0), (7.0, 1.0)),
                                    ] {
                                        painter.line_segment([center + egui::vec2(a.0, a.1), center + egui::vec2(b.0, b.1)], stroke);
                                    }
                                    if response.clicked() {
                                        selected = Some(ProfileAction::Export(path.clone()));
                                    }
                                    let response = ui.add_sized([42.0, 42.0], egui::Button::new("")
                                        .fill(egui::Color32::from_rgb(50, 30, 38)).corner_radius(8))
                                        .on_hover_text("Delete profile")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Delete profile"));
                                    let center = response.rect.center();
                                    let stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(238, 151, 151));
                                    let painter = ui.painter();
                                    for (a, b) in [
                                        ((-7.0, -5.0), (7.0, -5.0)),
                                        ((-3.0, -8.0), (3.0, -8.0)),
                                        ((-5.0, -3.0), (-4.0, 7.0)),
                                        ((5.0, -3.0), (4.0, 7.0)),
                                        ((-4.0, 7.0), (4.0, 7.0)),
                                        ((-1.5, -2.0), (-1.5, 4.0)),
                                        ((1.5, -2.0), (1.5, 4.0)),
                                    ] {
                                        painter.line_segment([center + egui::vec2(a.0, a.1), center + egui::vec2(b.0, b.1)], stroke);
                                    }
                                    if response.clicked() {
                                        selected = Some(ProfileAction::Delete(path));
                                    }
                                }
                            });
                        }
                    });
            }
        }
        Err(error) => { ui.label(format!("Cannot list profiles: {error}")); }
    }
    selected
}

pub fn update(
    mut contexts: EguiContexts,
    mut panel: NonSendMut<WorkspacePanel>,
    mut session: ResMut<Session>,
    mut servers: Query<&mut crate::visualizer::component::servers::Servers>,
    mut capture_statuses: Query<(&crate::visualizer::component::server::Server, &mut crate::visualizer::component::server::CaptureStatus)>,
    capture_events: Res<crate::visualizer::system::server_system::CaptureEvents>,
    package_queue: Res<crate::visualizer::resource::package_data_queue::PackageDataQueue>,
) {
    let Ok(ctx) = contexts.ctx_mut() else { return };
    if panel.workspace.is_none() {
        let workspace = WorkspaceWindow::new();
        panel.show_servers = false;
        panel.workspace = Some(workspace);
    }
    if !session.is_direct() { panel.show_save = false; }

    let mut previous = panel.workspace.as_ref().unwrap().servers.clone();
    {
        let workspace = panel.workspace.as_mut().unwrap();
        workspace.server_form.validate_state_execution();
        workspace.server_test_connection.validate_state_execution();
        workspace.process_actions();
    }
    if panel.workspace.as_ref().unwrap().servers != previous && session.active {
        let updated = &panel.workspace.as_ref().unwrap().servers;
        if add_servers_to_session(&mut servers, updated) {
            previous = updated.clone();
        } else {
            reload_session(&session);
        }
    }

    let mut selected_profile = None;
    if !session.active {
        // The original branding is embedded with the application, so it works
        // independently of the working directory on every supported platform.
        if panel.branding.is_none() {
            panel.branding = Some(BrandingTextures {
                isotipo: load_brand_texture(ctx, "worldservers-isotipo", crate::ui::style_global::ISOTIPO_BYTES),
                logotipo: load_brand_texture(ctx, "worldservers-logotipo", crate::ui::style_global::LOGOTIPO_BYTES),
            });
        }
        ctx.layer_painter(egui::LayerId::background())
            .rect_filled(ctx.viewport_rect(), 0.0, egui::Color32::from_black_alpha(77));
        if !panel.show_import && panel.delete_profile.is_none() && !panel.workspace.as_ref().unwrap().server_form.show {
        egui::Window::new("Welcome to WorldServers")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(egui::Frame::new()
                .fill(egui::Color32::from_rgb(9, 19, 32))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(44, 68, 91)))
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(28, 26)))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let width = (ui.ctx().content_rect().width() - 80.0).clamp(240.0, 420.0);
                ui.set_width(width);
                ui.horizontal(|ui| {
                    let branding = panel.branding.as_ref().unwrap();
                    if let Some(isotipo) = &branding.isotipo {
                        ui.add(egui::Image::from_texture(isotipo).fit_to_exact_size(egui::vec2(56.0, 56.0)));
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        if let Some(logotipo) = &branding.logotipo {
                            ui.add(egui::Image::from_texture(logotipo).fit_to_exact_size(egui::vec2(200.0, 33.25)));
                        } else {
                            ui.label(egui::RichText::new("WorldServers").size(22.0));
                        }
                        ui.label(egui::RichText::new("Welcome to WorldServers").size(12.0).color(egui::Color32::from_rgb(144, 162, 182)));
                    });
                });
                ui.add_space(24.0);
                ui.label(egui::RichText::new("Profiles").size(16.0).strong().color(egui::Color32::from_rgb(228, 237, 247)));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("Choose a profile to open your world.").size(12.0).color(egui::Color32::from_rgb(144, 162, 182)));
                ui.add_space(12.0);
                match profile_list(ui, true) {
                    Some(ProfileAction::Open(path)) => selected_profile = Some(path),
                    Some(ProfileAction::Delete(path)) => {
                        panel.delete_profile = Some(path);
                        panel.delete_error = None;
                    }
                    Some(ProfileAction::Export(path)) => {
                        panel.transfer_error = None;
                        panel.transfer_message = None;
                        let suggested = format!("{}.toml.gz", path.file_stem().unwrap_or_default().to_string_lossy());
                        if let Some(destination) = rfd::FileDialog::new().add_filter("Compressed profile", &["gz"]).set_file_name(&suggested).save_file() {
                            match crate::core::server::profile_transfer::export(&path, &destination, panel.export_secrets) {
                                Ok(()) => panel.transfer_message = Some(format!("Exported to {}", destination.display())),
                                Err(error) => panel.transfer_error = Some(error),
                            }
                        }
                    }
                    None => {}
                }
                ui.add_space(8.0);
                ui.checkbox(&mut panel.export_secrets, "Include passwords and passphrases when exporting")
                    .on_hover_text("Private key files are never included. Key paths may need to be updated on the destination computer.");
                if panel.export_secrets {
                    ui.colored_label(egui::Color32::from_rgb(234, 183, 100), "Anyone with the archive can read the included secrets.");
                }
                if let Some(error) = &panel.import_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                if let Some(message) = &panel.transfer_message {
                    ui.colored_label(egui::Color32::from_rgb(127, 209, 170), message);
                }
                if let Some(error) = &panel.transfer_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add_sized([ui.available_width(), 36.0], egui::Button::new("Import profile" )).clicked() {
                        panel.transfer_error = None;
                        panel.transfer_message = None;
                        if let Some(path) = rfd::FileDialog::new().add_filter("Compressed profile", &["gz"]).pick_file() {
                            let config_dir = crate::core::system::setup::config_path("".into());
                            match crate::core::server::profile_transfer::import(&path, &config_dir) {
                                Ok((saved, secrets)) => panel.transfer_message = Some(format!("Imported {}. {}", saved.file_name().unwrap_or_default().to_string_lossy(), if secrets { "Verify key paths on this computer." } else { "Edit servers to restore passwords or passphrases and verify key paths." })),
                                Err(error) => panel.transfer_error = Some(error),
                            }
                        }
                    }
                });
                ui.add_space(18.0);
                ui.separator();
                ui.add_space(18.0);
                let connect = egui::Button::new(egui::RichText::new("+   Direct server connection").size(14.0).strong().color(egui::Color32::WHITE))
                    .fill(egui::Color32::from_rgb(21, 105, 187))
                    .corner_radius(8);
                if ui.add_sized([ui.available_width(), 46.0], connect).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    let path = crate::core::system::setup::config_path("".into()).join(format!(".session-{}", uuid::Uuid::new_v4()));
                    crate::core::system::setup::set_active_profile(Some(path));
                    session.direct = true;
                    panel.workspace.as_mut().unwrap().servers.clear();
                    previous.clear();
                    panel.workspace.as_mut().unwrap().open_server_new_form();
                }
            });
        }
    }

    if let Some(path) = panel.delete_profile.clone() {
        egui::Window::new("Delete profile")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                let label = if filename == "servers.toml" { "Default (servers.toml)".into() } else { filename.into_owned() };
                ui.label(format!("Delete the profile {label}?"));
                ui.label("This permanently deletes the profile and its saved servers.");
                if let Some(error) = &panel.delete_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Delete profile").clicked() {
                        match std::fs::remove_file(&path) {
                            Ok(()) => panel.delete_profile = None,
                            Err(error) => panel.delete_error = Some(format!("Cannot delete profile: {error}")),
                        }
                    }
                    if ui.button("Cancel").clicked() { panel.delete_profile = None; }
                });
            });
    }

    if session.active {
        let workspace = panel.workspace.as_ref().unwrap();
        let dialog_open = panel.show_servers || panel.show_import || panel.show_save || panel.confirm_return || panel.pending_profile.is_some()
            || workspace.server_form.show || workspace.server_test_connection.show || workspace.confirm.show || workspace.operation_error.is_some();
        egui::Area::new("workspace_controls".into())
            .anchor(egui::Align2::LEFT_TOP, [12.0, 12.0])
            .show(ctx, |ui| {
                egui::Frame::window(ui.style())
                    .fill(egui::Color32::from_rgba_premultiplied(5, 10, 18, 210))
                    .inner_margin(egui::Margin::symmetric(7, 4))
                    .show(ui, |ui| {
                    ui.add_enabled_ui(!dialog_open, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if toolbar_button(ui, "← Back to menu") {
                                if session.is_direct() {
                                    panel.confirm_return = true;
                                } else {
                                    return_to_menu(false);
                                }
                            }
                            ui.separator();
                            if toolbar_button(ui, "Manage servers") { panel.show_servers = true; }
                            ui.separator();
                            if toolbar_button(ui, "+ Add server") {
                                panel.workspace.as_mut().unwrap().open_server_new_form();
                            }
                            ui.separator();
                            if toolbar_button(ui, "Change profile") {
                                panel.show_import = true;
                                panel.import_error = None;
                            }
                            if session.is_direct() {
                                ui.separator();
                                if toolbar_button(ui, "Save profile") {
                                    panel.show_save = true;
                                    panel.return_after_save = false;
                                    panel.profile_after_save = None;
                                    panel.save_error = None;
                                    panel.profile_name.clear();
                                }
                            }
                        });
                    });
                });
            });
    }

    if panel.confirm_return {
        egui::Window::new("Return to menu")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Save this direct session as a profile before returning?");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save profile").clicked() {
                        panel.confirm_return = false;
                        panel.return_after_save = true;
                        panel.profile_after_save = None;
                        panel.profile_name.clear();
                        panel.save_error = None;
                        panel.show_save = true;
                    }
                    if ui.button("Return without saving").clicked() {
                        return_to_menu(true);
                    }
                    if ui.button("Cancel").clicked() { panel.confirm_return = false; }
                });
            });
    }

    if session.active && panel.show_servers {
        let mut open = true;
        egui::Window::new("Manage servers")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(760.0)
            .default_height(360.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let workspace = panel.workspace.as_mut().unwrap();
                ui.set_min_width((ui.ctx().content_rect().width() - 100.0).clamp(300.0, 720.0));
                ui.label("Manage the servers in the current session.");
                ui.add_space(12.0);
                if workspace.servers.is_empty() {
                    ui.label("No servers in this session.");
                } else {
                    egui::ScrollArea::both().max_height(400.0).show(ui, |ui| {
                        egui::Grid::new("manage_servers_table")
                            .striped(true)
                            .spacing([24.0, 12.0])
                            .min_col_width(110.0)
                            .show(ui, |ui| {
                                for title in ["Name", "Address", "User", "Authentication", "Actions"] {
                                    ui.strong(title);
                                }
                                ui.end_row();
                                for server in workspace.servers.clone() {
                                    ui.label(&server.server_name);
                                    ui.label(format!("{}:{}", server.server_ip, server.server_port));
                                    ui.label(&server.ssh_user);
                                    ui.label(if server.use_password { "Password" } else { "SSH key" });
                                    ui.menu_button("Actions", |ui| {
                                        if ui.button("Edit").clicked() {
                                            workspace.open_server_edit_form(server.clone());
                                            ui.close();
                                        }
                                        if ui.button("Test connection").clicked() {
                                            workspace.test_server(server.clone());
                                            ui.close();
                                        }
                                        if ui.button("Delete").clicked() {
                                            workspace.delete_server(&server);
                                            ui.close();
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
                }
            });
        if !open { panel.show_servers = false; }
        let workspace = panel.workspace.as_ref().unwrap();
        if workspace.server_form.show || workspace.server_test_connection.show || workspace.confirm.show {
            panel.show_servers = false;
        }
    }

    if panel.show_import {
        egui::Window::new("Change profile")
            .collapsible(false)
            .resizable(false)
            .default_width(500.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(480.0);
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Available profiles").size(17.0).strong());
                ui.add_space(10.0);
                if let Some(ProfileAction::Open(path)) = profile_list(ui, false) {
                    selected_profile = Some(path);
                }
                ui.add_space(8.0);
                ui.small("Select a profile to switch to its servers. Obfuscated profiles must originate on this machine.");
                if let Some(error) = &panel.import_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                ui.add_space(12.0);
                if ui.add_sized([120.0, 32.0], egui::Button::new("Cancel")).clicked() { panel.show_import = false; }
                ui.add_space(8.0);
            });
    }

    if session.active && session.is_direct() {
        if let Some(path) = selected_profile.take() {
            panel.pending_profile = Some(path);
            panel.show_import = false;
        }
    }

    if panel.pending_profile.is_some() {
        egui::Window::new("Unsaved direct session")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Save this session as a profile before switching?");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save profile").clicked() {
                        panel.profile_after_save = panel.pending_profile.take();
                        panel.return_after_save = false;
                        panel.profile_name.clear();
                        panel.save_error = None;
                        panel.show_save = true;
                    }
                    if ui.button("Switch without saving").clicked() {
                        selected_profile = panel.pending_profile.take();
                    }
                    if ui.button("Cancel").clicked() { panel.pending_profile = None; }
                });
            });
    }

    if let Some(path) = selected_profile {
        panel.import_error = None;
        match Server::read_profile(&path) {
            Ok(loaded) => {
                let temporary = if session.active && session.is_direct() {
                    crate::core::system::setup::active_profile()
                } else { None };
                crate::core::system::setup::set_active_profile(Some(path));
                if let Some(temporary) = temporary {
                    if temporary.extension().is_none() && temporary.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".session-")) {
                        let _ = std::fs::remove_file(temporary);
                    }
                }
                let was_active = session.active;
                session.direct = false;
                panel.workspace.as_mut().unwrap().servers = loaded;
                previous = panel.workspace.as_ref().unwrap().servers.clone();
                panel.show_import = false;
                if was_active { reload_session(&session); }
                if let Ok(mut list) = servers.single_mut() {
                    *list = crate::visualizer::component::servers::Servers::create();
                    session.active = true;
                }
            }
            Err(error) => panel.import_error = Some(error),
        }
    }

    if panel.show_save && session.is_direct() {
        egui::Window::new("Save profile")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label("Save the current servers as a new profile.");
                ui.add_space(8.0);
                ui.label("Profile name");
                ui.text_edit_singleline(&mut panel.profile_name);
                if let Some(error) = &panel.save_error { ui.colored_label(egui::Color32::LIGHT_RED, error); }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Save profile").clicked() {
                        let name = panel.profile_name.trim();
                        if name.is_empty() || name == "." || name == ".." || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
                            panel.save_error = Some("Enter a valid profile name without path separators or special filename characters.".into());
                        } else {
                            let name = name.strip_suffix(".toml").unwrap_or(name);
                            if name.is_empty() || name == "." || name == ".." {
                                panel.save_error = Some("Enter a valid profile name.".into());
                                return;
                            }
                            let path = crate::core::system::setup::config_path("".into()).join(format!("{name}.toml"));
                            match Server::save_profile(&path, &panel.workspace.as_ref().unwrap().servers) {
                                Ok(()) => {
                                    let temporary = if session.is_direct() { crate::core::system::setup::active_profile() } else { None };
                                    crate::core::system::setup::set_active_profile(Some(path));
                                    if let Some(temporary) = temporary {
                                        if temporary.extension().is_none() && temporary.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".session-")) {
                                            let _ = std::fs::remove_file(temporary);
                                        }
                                    }
                                    session.direct = false;
                                    panel.show_save = false;
                                    if panel.return_after_save {
                                        return_to_menu(false);
                                    }
                                    if let Some(next_profile) = panel.profile_after_save.take() {
                                        match Server::read_profile(&next_profile) {
                                            Ok(_) => {
                                                crate::core::system::setup::set_active_profile(Some(next_profile));
                                                reload_session(&session);
                                            }
                                            Err(error) => {
                                                panel.import_error = Some(error);
                                                panel.show_import = true;
                                            }
                                        }
                                    }
                                }
                                Err(error) => panel.save_error = Some(error),
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        panel.show_save = false;
                        panel.return_after_save = false;
                        panel.profile_after_save = None;
                    }
                });
            });
    }

    let workspace = panel.workspace.as_mut().unwrap();
    if let Some(error) = workspace.operation_error.clone() {
        egui::Modal::new("workspace_operation_error".into()).show(ctx, |ui| {
            ui.heading("Unable to update servers");
            ui.colored_label(egui::Color32::LIGHT_RED, error);
            if ui.button("Close").clicked() { workspace.operation_error = None; }
        });
    }
    if workspace.server_form.show || workspace.server_test_connection.show || workspace.confirm.show {
        egui::Area::new("workspace_dialogs".into()).show(ctx, |ui| {
            if workspace.server_form.show { modal_server_form_view::render(ui, workspace); }
            if workspace.server_test_connection.show { modal_test_server_connection::render(ui, workspace); }
            if workspace.confirm.show { confirm_view::render(ui, workspace); }
        });
    }
    if workspace.servers != previous {
        if session.active {
            if !add_servers_to_session(&mut servers, &workspace.servers) {
                reload_session(&session);
            }
        } else if let Ok(mut list) = servers.single_mut() {
            *list = crate::visualizer::component::servers::Servers::create();
            session.active = true;
        }
    }
    // Do not stack the warning over another workspace dialog. Both capture
    // directions describe the same problem, so show only one warning/server.
    if session.active && !workspace.server_form.show && !workspace.server_test_connection.show
        && !workspace.confirm.show && workspace.operation_error.is_none()
        && !panel.show_servers && !panel.show_import && !panel.show_save
        && !panel.confirm_return && panel.pending_profile.is_none() && panel.profile_after_save.is_none()
        && panel.delete_profile.is_none()
    {
        let candidate = capture_statuses.iter_mut().find_map(|(server, status)| {
            let id = server.uuid?;
            capture_warning_needed(&status, panel.dismissed_capture_warnings.contains(&id))
                .then(|| (id, server.name.clone()))
        });
        if let Some((id, name)) = candidate {
            let mut retry = false;
            let mut dismiss = false;
            let server = servers.single().ok().and_then(|list| list.list_original_servers.iter().find(|s| s.uuid == Some(id)).cloned());
            egui::Modal::new("capture_permission_warning".into()).show(ctx, |ui| {
                ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(220.0, 580.0));
                ui.heading("Traffic capture needs permission");
                ui.label(format!("{name}: sudo requires a password to run tcpdump. SSH and metrics can still work, but the affected traffic capture is unavailable."));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 210.0).max(80.0)).show(ui, |ui| {
                    ui.label("On the server, find the tcpdump path and default network interface:");
                    ui.add(egui::Label::new(egui::RichText::new("command -v tcpdump\nip -o -4 route show to default | awk 'NR == 1 {print $5}'").monospace()).selectable(true));
                    ui.add_space(6.0);
                    ui.label("Open the sudoers editor with sudo visudo -f /etc/sudoers.d/worldservers. Replace the placeholders below with the detected path and interface, then add these two rules:");
                    if let Some(server) = &server {
                        let user = modal_server_form_view::sudoers_token(Some(&server.ssh_user), "USER", false);
                        let rules = format!("{} ALL=(root) NOPASSWD: <tcpdump-path> -i <interface> -nn -tt -l inbound and not port {}\n{} ALL=(root) NOPASSWD: <tcpdump-path> -i <interface> -nn -tt -l outbound and not port {}", user, server.server_port, user, server.server_port);
                        ui.add(egui::Label::new(egui::RichText::new(rules).monospace()).selectable(true));
                    }
                    ui.label("After saving the rules, retry the capture.");
                    ui.add_space(6.0);
                    ui.label("Cancel or Ignore closes this warning for the session. The server stays in the session and its capture error remains visible in server details.");
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Retry capture").clicked() { retry = true; }
                    if ui.button("Cancel").clicked() { dismiss = true; }
                    if ui.button("Ignore").clicked() { dismiss = true; }
                });
            });
            if dismiss { panel.dismissed_capture_warnings.insert(id); }
            if retry {
                if let Some(server) = &server {
                        if let Some((_, mut status)) = capture_statuses.iter_mut().find(|(s, _)| s.uuid == Some(id)) {
                            crate::visualizer::system::server_system::retry_failed_capture(server, &mut status, &package_queue, &capture_events);
                        }
                }
            }
        }
    }
}

fn capture_warning_needed(status: &crate::visualizer::component::server::CaptureStatus, dismissed: bool) -> bool {
    !dismissed && (is_sudo_password_error(&status.inbound) || is_sudo_password_error(&status.outbound))
}

fn is_sudo_password_error(direction: &crate::visualizer::component::server::CaptureDirection) -> bool {
    match direction {
        crate::visualizer::component::server::CaptureDirection::Error(message) => {
            let message = message.to_ascii_lowercase();
            message.contains("sudo:") && (message.contains("password") || message.contains("no tty"))
        }
        _ => false,
    }
}

fn toolbar_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(egui::Button::new(
        egui::RichText::new(label).size(11.0).color(egui::Color32::from_rgb(150, 196, 229)),
    ).frame(false))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::{capture_warning_needed, is_temporary_session, is_sudo_password_error};
    use crate::visualizer::component::server::{CaptureDirection, CaptureStatus};
    use std::path::Path;

    #[test]
    fn embedded_branding_decodes_for_egui() {
        for (bytes, dimensions) in [
            (crate::ui::style_global::ISOTIPO_BYTES, [459, 459]),
            (crate::ui::style_global::LOGOTIPO_BYTES, [800, 133]),
        ] {
            assert_eq!(super::decode_brand_image(bytes).unwrap().size, dimensions);
        }
    }

    #[test]
    fn only_direct_session_files_are_temporary() {
        assert!(is_temporary_session(Path::new(".config/.session-1234")));
        assert!(!is_temporary_session(Path::new(".config/servers.toml")));
        assert!(!is_temporary_session(Path::new(".config/.session-backup.toml")));
        assert!(!is_temporary_session(Path::new(".config/production.toml")));
    }

    #[test]
    fn capture_warning_requires_a_real_sudo_password_error() {
        assert!(is_sudo_password_error(&CaptureDirection::Error("inbound tcpdump stopped: sudo: a password is required".into())));
        assert!(is_sudo_password_error(&CaptureDirection::Error("sudo: no tty present".into())));
        assert!(!is_sudo_password_error(&CaptureDirection::Error("tcpdump: device not found".into())));
        assert!(!is_sudo_password_error(&CaptureDirection::Error("SSH password authentication failed".into())));
        assert!(!is_sudo_password_error(&CaptureDirection::Active));
    }

    #[test]
    fn actual_capture_error_warns_until_dismissed_in_any_session() {
        let mut status = CaptureStatus {
            inbound: CaptureDirection::Active,
            outbound: CaptureDirection::Connecting,
        };
        assert!(!capture_warning_needed(&status, false));
        status.outbound = CaptureDirection::Error("sudo: a password is required".into());
        assert!(capture_warning_needed(&status, false));
        // Cancel and Ignore suppress subsequent prompts for this server in the session.
        assert!(!capture_warning_needed(&status, true));
        status.outbound = CaptureDirection::Connecting;
        assert!(!capture_warning_needed(&status, false));
        status.inbound = CaptureDirection::Error("sudo: no tty present".into());
        assert!(capture_warning_needed(&status, false));
    }
}
