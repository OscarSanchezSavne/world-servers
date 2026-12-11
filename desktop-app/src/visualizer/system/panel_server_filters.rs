use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::visualizer;

pub fn update(
    mut contexts: EguiContexts,
    mut servers_query: Query<(Entity, &mut visualizer::component::server::Server)>,
    mut filter_state: ResMut<visualizer::resource::server_filter_state::ServerFilterState>,
    mut directory: ResMut<visualizer::resource::ip_directory::IpDirectory>,
    session: Res<visualizer::system::workspace_panel::Session>,
    mut lookup: ResMut<visualizer::resource::public_ip_lookup::PublicIpLookup>,
    mut selected: ResMut<visualizer::entity::server_entity::SelectedServer>,
    mut commands: Commands,
    camera: Query<(Entity, &visualizer::component::world_camera::WorldCamera), With<Camera3d>>,
    queue: Res<visualizer::resource::package_data_queue::PackageDataQueue>,
) {
    if !session.active { return; }
    let Ok(ctx) = contexts.ctx_mut() else { return; };

    let total = servers_query.iter().count();
    let visible = servers_query.iter().filter(|(_, server)| server.visible).count();
    let panel_width = (ctx.content_rect().width() - 32.0).clamp(160.0, 205.0);

    egui::Area::new("ServerFilters".into())
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_TOP, [-8.0, 8.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(9, 19, 32, 235))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(44, 68, 91)))
                .corner_radius(7)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(panel_width);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Traffic").size(12.0).strong()
                                .color(egui::Color32::from_rgb(235, 243, 252)));
                            ui.label(egui::RichText::new(format!("Traffic shown for {visible} of {total} servers"))
                                .size(10.0).color(egui::Color32::from_rgb(145, 166, 188)));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if filter_state.minimized { "+" } else { "−" };
                            if ui.add_sized([22.0, 20.0], egui::Button::new(label))
                                .on_hover_text(if filter_state.minimized { "Expand traffic filters" } else { "Collapse traffic filters" })
                                .clicked() {
                                filter_state.minimized = !filter_state.minimized;
                            }
                        });
                    });

                    if filter_state.minimized { return; }
                    ui.add_space(7.0);
                    if ui.link("IP directory").on_hover_text("View and edit shared IP aliases").clicked() {
                        filter_state.directory_open = true;
                    }
                    let mut enabled = lookup.enabled;
                    if ui.checkbox(&mut enabled, "Public IP lookup")
                        .on_hover_text("Automatically sends public external IPs without an alias to RIPEstat. Uses the system curl command. The result is a network registration, not necessarily the host's identity or location.").changed() {
                        if let Err(error) = lookup.set_enabled(enabled) { lookup.last_error = Some(format!("Cannot save preference: {error}")); }
                    }
                    ui.label(egui::RichText::new("Sends external IPs to RIPEstat").size(10.0)
                        .color(egui::Color32::from_rgb(145, 166, 188)));
                    if lookup.enabled {
                        if let Some(error) = &lookup.last_error {
                            ui.label(egui::RichText::new("IP lookup unavailable").size(10.0).color(egui::Color32::from_rgb(245, 193, 102)))
                                .on_hover_text(error);
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("SERVERS").size(10.0).strong()
                            .color(egui::Color32::from_rgb(117, 163, 191)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.link("Hide traffic").clicked() {
                                for (_, mut server) in &mut servers_query { server.visible = false; }
                            }
                            if ui.link("Show traffic").clicked() {
                                for (_, mut server) in &mut servers_query { server.visible = true; }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut filter_state.search).hint_text("Search name or IP").desired_width(ui.available_width()));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut filter_state.show_registered, "Registered");
                        ui.checkbox(&mut filter_state.show_external, "External");
                    });
                    if total == 0 {
                        ui.label(egui::RichText::new("No servers to display yet.")
                            .size(12.0).color(egui::Color32::from_rgb(145, 166, 188)));
                    } else {
                        egui::ScrollArea::vertical().max_height(150.0)
                            .auto_shrink([false, true]).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let search = filter_state.search.trim().to_lowercase();
                                let mut servers: Vec<_> = servers_query.iter_mut().filter(|(_, server)| {
                                    (if server.external { filter_state.show_external } else { filter_state.show_registered })
                                        && (server.name.to_lowercase().contains(&search) || server.ip.to_lowercase().contains(&search))
                                }).collect();
                                servers.sort_by(|a, b| a.1.external.cmp(&b.1.external).then_with(|| a.1.name.cmp(&b.1.name)));
                                if servers.is_empty() { ui.label("No matching servers."); }
                                for (entity, mut server) in servers {
                                    egui::Frame::new()
                                        .fill(egui::Color32::from_rgb(20, 36, 55))
                                        .corner_radius(6)
                                        .inner_margin(egui::Margin::symmetric(5, 3))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let name = server.name.clone();
                                                ui.checkbox(&mut server.visible, "").on_hover_text(format!("Show traffic for {}", server.ip));
                                                let action_width = if server.external { 44.0 } else { 64.0 };
                                                let label_width = (ui.available_width() - action_width).max(25.0);
                                                if ui.add_sized([label_width, 18.0], egui::Button::new(egui::RichText::new(name).size(12.0)).frame(false))
                                                    .on_hover_text(format!("Select and center {}", server.ip)).clicked() {
                                                    selected.0 = Some(entity);
                                                    if let Ok((camera_entity, camera)) = camera.single() {
                                                        commands.entity(camera_entity).insert(visualizer::component::world_camera::Zoom {
                                                            target: server.position, target_distance: 25.0, start_focus: camera.focus,
                                                            start_distance: camera.distance, elapsed: 0.0,
                                                        });
                                                    }
                                                }
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    if server.external {
                                                        if ui.small_button("Alias").on_hover_text("Associate an alias with this IP").clicked() {
                                                            filter_state.edit_existing_alias(&server.ip, directory.alias(&server.ip));
                                                        }
                                                    } else {
                                                        ui.label(egui::RichText::new("Registered")
                                                            .size(10.0).color(egui::Color32::from_rgb(143, 165, 184)));
                                                    }
                                                });
                                            });
                                            if server.external && directory.alias(&server.ip).is_none() {
                                                if let Some(info) = lookup.info(&server.ip) {
                                                    let detail = match (&info.organization, &info.country) {
                                                        (Some(org), Some(country)) => format!("{org} · {country}"),
                                                        (Some(org), None) => org.clone(),
                                                        (None, Some(country)) => country.clone(),
                                                        _ => String::new(),
                                                    };
                                                    ui.label(egui::RichText::new(detail).size(10.0).color(egui::Color32::from_rgb(145, 166, 188)))
                                                        .on_hover_text("Network registration from RIPEstat, not the hostname or necessarily the server's location.");
                                                }
                                            }
                                        });
                                    ui.add_space(2.0);
                                }
                            });
                    }
                    ui.add_space(7.0);
                    ui.separator();
                    ui.add_space(5.0);
                    ui.label(egui::RichText::new("SERVER STATUS").size(10.0).strong()
                        .color(egui::Color32::from_rgb(117, 163, 191)));
                    egui::Grid::new("server_status_legend").spacing([10.0, 3.0]).show(ui, |ui| {
                        legend_item(ui, egui::Color32::from_rgb(154, 101, 32), "Starting");
                        legend_item(ui, egui::Color32::from_rgb(18, 120, 88), "Capturing");
                        ui.end_row();
                        legend_item(ui, egui::Color32::from_rgb(154, 48, 56), "Error");
                        legend_item(ui, egui::Color32::from_rgb(68, 77, 88), "Stale metrics");
                        ui.end_row();
                    });
                    ui.label(egui::RichText::new("Server size reflects total RAM.").size(10.0)
                        .color(egui::Color32::from_rgb(145, 166, 188)));
                    ui.add_space(5.0);
                    if queue.dropped_count() > 0 {
                        ui.label(egui::RichText::new(format!("Animation sampled: {} events omitted", queue.dropped_count()))
                            .size(10.0).color(egui::Color32::from_rgb(245, 193, 102)))
                            .on_hover_text("Only animation events are counted; this is not a measure of lost network bytes.");
                    }
                    ui.label(egui::RichText::new("PACKET COLORS").size(10.0).strong()
                        .color(egui::Color32::from_rgb(117, 163, 191)));
                    ui.add_space(5.0);
                    egui::Grid::new("traffic_color_legend").spacing([14.0, 4.0]).show(ui, |ui| {
                        legend_item(ui, egui::Color32::from_rgb(46, 128, 237), "External in");
                        legend_item(ui, egui::Color32::from_rgb(232, 122, 23), "External out");
                        ui.end_row();
                        legend_item(ui, egui::Color32::from_rgb(140, 79, 245), "Internal in");
                        legend_item(ui, egui::Color32::from_rgb(237, 56, 140), "Internal out");
                        ui.end_row();
                    });
                });
        });

    if filter_state.directory_open {
        egui::Modal::new("ip_directory_modal".into()).show(ctx, |ui| {
                ui.set_min_width(420.0);
                ui.heading("IP directory");
                ui.label("Aliases are shared across all profiles.");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut filter_state.directory_search).hint_text("Search IP or alias"));
                    if ui.button("Add IP").clicked() {
                        filter_state.edit_ip = Some(String::new());
                        filter_state.edit_alias.clear();
                        filter_state.edit_error = None;
                        filter_state.editing_new_ip = true;
                        filter_state.directory_open = false;
                    }
                });
                if let Some(error) = &directory.load_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                let search = filter_state.directory_search.trim().to_lowercase();
                let entries: Vec<_> = directory.entries().filter(|(ip, alias)| ip.to_lowercase().contains(&search) || alias.to_lowercase().contains(&search))
                    .map(|(ip, alias)| (ip.to_string(), alias.to_string())).collect();
                if entries.is_empty() { ui.label("No matching aliases."); }
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (ip, alias) in entries {
                        ui.horizontal(|ui| {
                            ui.label(format!("{alias}  ({ip})"));
                            if ui.small_button("Edit").clicked() {
                                filter_state.edit_existing_alias(&ip, Some(&alias));
                            }
                        });
                    }
                });
                ui.add_space(8.0);
                if ui.button("Close").clicked() { filter_state.directory_open = false; }
            });
    }

    if let Some(ip) = filter_state.edit_ip.clone() {
        egui::Modal::new("ip_alias_edit_modal".into()).show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.heading("Associate IP alias");
                if filter_state.editing_new_ip {
                    ui.label("IP address");
                    if let Some(value) = filter_state.edit_ip.as_mut() { ui.text_edit_singleline(value); }
                } else {
                    ui.label(format!("IP address: {ip}"));
                }
                ui.label("Alias (shared across profiles)");
                ui.text_edit_singleline(&mut filter_state.edit_alias);
                if let Some(error) = &filter_state.edit_error { ui.colored_label(egui::Color32::LIGHT_RED, error); }
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        let address = filter_state.edit_ip.as_deref().unwrap_or("").trim().to_string();
                        if filter_state.editing_new_ip && directory.alias(&address).is_some() {
                            filter_state.edit_error = Some("This IP already has an alias; edit it from the directory.".into());
                        } else if filter_state.edit_alias.trim().is_empty() && directory.alias(&address).is_none() {
                            filter_state.edit_error = Some("Enter an alias.".into());
                        } else { match directory.set_alias(&address, &filter_state.edit_alias) {
                            Ok(()) => filter_state.edit_ip = None,
                            Err(error) => filter_state.edit_error = Some(error),
                        } }
                    }
                    if directory.alias(&ip).is_some() && ui.button("Remove alias").clicked() {
                        match directory.set_alias(&ip, "") {
                            Ok(()) => filter_state.edit_ip = None,
                            Err(error) => filter_state.edit_error = Some(error),
                        }
                    }
                    if ui.button("Cancel").clicked() { filter_state.edit_ip = None; }
                });
            });
    }
}

fn legend_item(ui: &mut egui::Ui, color: egui::Color32, label: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        ui.label(egui::RichText::new(label).size(10.0).color(egui::Color32::from_rgb(178, 195, 211)));
    });
}
