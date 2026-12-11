use bevy::ecs::{entity::{Entity}, system::{Commands, Query, Res, ResMut}};
use bevy_egui::{egui, EguiContexts};
use uuid::Uuid;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::SystemTime;
use chrono::{DateTime, Local, TimeZone, Utc};

use crate::{ui::utilities::ExecutionState, visualizer};

pub fn update(
    mut contexts: EguiContexts,
    mut log_lines: ResMut<visualizer::resource::log_buffer::LogBuffer>,
    session: Res<visualizer::system::workspace_panel::Session>,
    mut history: ResMut<visualizer::resource::metrics_history::MetricsHistory>,
    server_lists: Query<&visualizer::component::servers::Servers>,
    mut alerts_open: bevy::ecs::system::Local<bool>,
    mut alert_log: bevy::ecs::system::Local<AlertLog>,
) {
    if !session.active { *alert_log = AlertLog::default(); return; }
    let Ok(ctx) = contexts.ctx_mut() else { return; };
    alert_log.update(&history, &server_lists);
    let servers: Vec<_> = server_lists.iter().flat_map(|list| list.list.iter())
        .filter(|server| !server.external).collect();
    // Account for both frames and their margins so the panels fit side by side.
    let available_width = (ctx.content_rect().width() - 50.0).max(160.0);
    let alerts_width = if *alerts_open {
        (available_width * 0.55).clamp(160.0, 460.0)
    } else {
        125.0_f32.min(available_width * 0.4)
    };
    let width = (if log_lines.minimized { 220.0_f32 } else { 380.0_f32 })
        .min((available_width - alerts_width).max(80.0));
    egui::Area::new("AlertsPanel".into())
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, [-width - 30.0, -8.0])
        .show(ctx, |ui| {
            alerts_panel(ui, &mut history, &servers, &mut alerts_open, &mut alert_log, alerts_width);
        });
    egui::Area::new("LiveLog".into())
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, [-8.0, -8.0])
        .show(ctx, |ui| {
            egui::Frame::window(ui.style())
                .fill(egui::Color32::from_rgba_premultiplied(5, 10, 18, 220))
                .show(ui, |ui| {
                  ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("SSH connection log").color(egui::Color32::from_rgb(100, 180, 255)).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if log_lines.minimized { "+" } else { "−" };
                            if ui.small_button(label).on_hover_text("Show or hide connection log").clicked() {
                                log_lines.minimized = !log_lines.minimized;
                            }
                        });
                    });
                    if !log_lines.minimized {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut log_lines.search).hint_text("Filter log").desired_width(130.0));
                            ui.checkbox(&mut log_lines.errors_only, "Errors");
                            if ui.small_button("Copy").on_hover_text("Copy visible log").clicked() {
                                let search = log_lines.search.to_lowercase();
                                let text = log_lines.iter().filter(|line| (!log_lines.errors_only || line.contains("ERROR ")) && line.to_lowercase().contains(&search)).cloned().collect::<Vec<_>>().join("\n");
                                ui.ctx().copy_text(text);
                            }
                        });
                        let search = log_lines.search.to_lowercase();
                        egui::ScrollArea::vertical().stick_to_bottom(true).max_height(140.0).show(ui, |ui| {
                            let mut shown = false;
                            for line in log_lines.iter().filter(|line| (!log_lines.errors_only || line.contains("ERROR ")) && line.to_lowercase().contains(&search)) {
                                shown = true;
                                let color = if line.contains("ERROR ") { egui::Color32::from_rgb(255, 150, 150) } else { egui::Color32::from_rgb(190, 218, 205) };
                                ui.label(egui::RichText::new(line).size(11.0).color(color));
                            }
                            if !shown { ui.label(egui::RichText::new("No matching messages.").weak()); }
                        });
                    }
                  });
                });
        });
}

fn alerts_panel(
    ui: &mut egui::Ui,
    history: &mut visualizer::resource::metrics_history::MetricsHistory,
    servers: &[&visualizer::component::server::Server],
    open: &mut bool,
    alert_log: &mut AlertLog,
    width: f32,
) -> egui::Response {
    use visualizer::resource::metrics_history::{AlertState, Metric};
    let active_count = servers.iter().filter_map(|server| server.uuid)
        .flat_map(|id| [Metric::Cpu, Metric::Ram, Metric::Disk].map(|metric| history.alert(id, metric)))
        .filter(|state| matches!(state, AlertState::Alert))
        .count();
    egui::Frame::window(ui.style())
        .fill(egui::Color32::from_rgba_premultiplied(5, 10, 18, 220))
        .show(ui, |ui| {
          ui.vertical(|ui| {
            ui.set_width(width);
            let mut just_opened = false;
            ui.horizontal(|ui| {
                let heading = if active_count > 0 { format!("Alerts ({active_count})") } else { "Alerts".to_owned() };
                ui.label(egui::RichText::new(heading)
                    .color(if active_count > 0 { egui::Color32::LIGHT_RED } else { egui::Color32::from_rgb(100, 180, 255) }).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(if *open { "−" } else { "+" }).on_hover_text("Show or hide alerts").clicked() {
                        *open = !*open;
                        just_opened = *open;
                    }
                });
            });
            if *open {
                let screen_height = ui.ctx().content_rect().height();
                let available_height = (screen_height - 85.0).max(60.0);
                let body_height = (screen_height * 0.6).clamp(260.0, 520.0).min(available_height);
                let mut scroll = egui::ScrollArea::vertical().id_salt("alerts_panel_content")
                    .min_scrolled_height(body_height).max_height(body_height).auto_shrink([false, false]);
                if just_opened { scroll = scroll.vertical_scroll_offset(0.0); }
                scroll.show(ui, |ui| {
                ui.separator();
                ui.label(egui::RichText::new("Maximum usage").strong());
                threshold_slider(ui, "CPU", &mut history.cpu_threshold);
                threshold_slider(ui, "Memory", &mut history.ram_threshold);
                threshold_slider(ui, "Disk", &mut history.disk_threshold);
                ui.add(egui::Slider::new(&mut history.minimum_samples, 1..=120).text("consecutive readings"));
                ui.label(egui::RichText::new("Shared across servers for this session. Failed readings reset the count.")
                    .size(10.0).color(egui::Color32::GRAY));
                ui.separator();
                ui.label(egui::RichText::new("Current alerts").strong());
                ui.label(egui::RichText::new("Active and pending threshold crossings.").size(10.0).color(egui::Color32::GRAY));
                let max_height = (ui.ctx().content_rect().height() * 0.35).clamp(70.0, 250.0);
                egui::ScrollArea::vertical().id_salt("all_metric_alerts").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
                    let mut shown = false;
                    for server in servers {
                        let Some(uuid) = server.uuid else { continue; };
                        for (label, metric) in [("CPU", Metric::Cpu), ("Memory", Metric::Ram), ("Disk", Metric::Disk)] {
                            let (status, color) = match history.alert(uuid, metric) {
                                AlertState::Alert => ("Threshold exceeded".to_owned(), egui::Color32::LIGHT_RED),
                                AlertState::Pending { consecutive, required } => (format!("Pending ({consecutive}/{required})"), egui::Color32::YELLOW),
                                _ => continue,
                            };
                            shown = true;
                            let value = history.samples(uuid).last().map(|sample| match metric {
                                Metric::Cpu => sample.cpu,
                                Metric::Ram => sample.ram,
                                Metric::Disk => sample.disk,
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new(&server.name).strong());
                                ui.label(format!("{label} {:.0}%", value.unwrap_or_default() * 100.0));
                                ui.colored_label(color, status);
                            });
                        }
                    }
                    if !shown { ui.label(egui::RichText::new("No active or pending alerts.").weak()); }
                });
                ui.separator();
                alert_history_panel(ui, alert_log);
                });
            }
          });
        }).response
}

fn alert_history_panel(ui: &mut egui::Ui, alert_log: &mut AlertLog) -> egui::Rect {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Alert history · this session").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!alert_log.events.is_empty(), egui::Button::new("Clear alerts"))
                .on_hover_text("Clear the history; current alerts remain visible.").clicked() {
                alert_log.clear_history();
            }
        });
    });
    egui::ScrollArea::vertical().id_salt("metric_alert_history")
        .max_height((ui.ctx().content_rect().height() * 0.2).clamp(50.0, 150.0))
        .auto_shrink([false, true]).show(ui, |ui| {
            if alert_log.events.is_empty() {
                ui.label(egui::RichText::new("No alert events yet.").weak());
            }
            for event in alert_log.events.iter().rev() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(&event.time).size(10.0).color(egui::Color32::GRAY));
                    ui.label(egui::RichText::new(&event.server).strong());
                    ui.label(event.metric);
                    ui.colored_label(if event.active { egui::Color32::LIGHT_RED } else if event.status == "Unavailable" { egui::Color32::GRAY } else { egui::Color32::LIGHT_GREEN }, event.status);
                });
            }
        }).inner_rect
}

#[derive(Default)]
pub(crate) struct AlertLog {
    active: HashMap<(Uuid, u8), bool>,
    events: VecDeque<AlertEvent>,
}

struct AlertEvent {
    time: String,
    server: String,
    metric: &'static str,
    active: bool,
    status: &'static str,
}

impl AlertLog {
    fn clear_history(&mut self) {
        self.events.clear();
    }

    fn update(&mut self, history: &visualizer::resource::metrics_history::MetricsHistory,
        server_lists: &Query<&visualizer::component::servers::Servers>) {
        use visualizer::resource::metrics_history::Metric;
        let mut present = HashSet::new();
        for server in server_lists.iter().flat_map(|list| list.list.iter()).filter(|s| !s.external) {
            let Some(id) = server.uuid else { continue; };
            for (index, metric, label) in [(0, Metric::Cpu, "CPU"), (1, Metric::Ram, "Memory"), (2, Metric::Disk, "Disk")] {
                let key = (id, index);
                present.insert(key);
                self.observe(key, history.alert(id, metric), &server.name, label);
            }
        }
        self.active.retain(|key, _| present.contains(key));
    }

    fn observe(&mut self, key: (Uuid, u8), state: visualizer::resource::metrics_history::AlertState,
        server: &str, metric: &'static str) {
        use visualizer::resource::metrics_history::AlertState;
        let active = matches!(state, AlertState::Alert);
        let previous = self.active.insert(key, active).unwrap_or(false);
        if active == previous { return; }
        self.events.push_back(AlertEvent {
            time: format_alert_time(SystemTime::now(), &Local),
            server: server.to_owned(), metric, active,
            status: if active { "Threshold exceeded" } else if matches!(state, AlertState::Unavailable) { "Unavailable" } else { "Recovered" },
        });
        if self.events.len() > 200 { self.events.pop_front(); }
    }

}

fn format_alert_time<Tz: TimeZone>(time: SystemTime, timezone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let utc: DateTime<Utc> = time.into();
    utc.with_timezone(timezone).format("%H:%M:%S").to_string()
}

#[cfg(test)]
mod local_time_tests {
    use super::format_alert_time;
    use chrono::FixedOffset;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn formats_time_in_the_requested_timezone_across_day_boundaries() {
        let time = UNIX_EPOCH + Duration::from_secs(2 * 3600 + 15 * 60 + 9);
        assert_eq!(format_alert_time(time, &FixedOffset::west_opt(5 * 3600).unwrap()), "21:15:09");
        assert_eq!(format_alert_time(time, &FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap()), "07:45:09");
    }
}

fn threshold_slider(ui: &mut egui::Ui, label: &str, value: &mut f32) {
    let mut percent = *value * 100.0;
    if ui.add(egui::Slider::new(&mut percent, 1.0..=100.0).text(format!("{label} %")).fixed_decimals(0)).changed() {
        *value = percent / 100.0;
    }
}

pub fn handle_server_ssh_messages(
    mut log: ResMut<visualizer::resource::log_buffer::LogBuffer>,
    servers_list: Query<&visualizer::component::servers::Servers>,
    server_query: Query<Entity>,
    mut commands: Commands,
) 
{
    let mut messages = Vec::new();
    if let Ok(rx) = log.rx.lock() {
        let servers_list= servers_list.single().unwrap();
        let servers_list= servers_list.list.clone();
        
        let get_server= |server_uuid: Uuid|{
            servers_list.iter().find(
                |server| server.uuid == Some(server_uuid)
            ).cloned()
        };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ExecutionState::Message(server_uuid, text) => {
                    if let Some(server_model) = get_server(server_uuid) {
                        messages.push(format!("[{}] {}", server_model.name, text));
                    }
                },
                ExecutionState::HostKeyUnknown(server_uuid, prompt) => {
                    let _ = prompt.response.send(false);
                    if let Some(server_model) = get_server(server_uuid) {
                        messages.push(format!("[{}] ERROR : SSH host key requires confirmation. Use Test connection to verify it.", server_model.name));
                    }
                },
                ExecutionState::Done(server_uuid) => {
                    if let Some(server_model) = get_server(server_uuid) {
                        if let Some(entity) = server_model.entity {
                            if let Ok(server) = server_query.get(entity) {
                                commands.entity(server).insert(visualizer::component::server::ServerState::Inline);
                            }
                        }
                        messages.push(format!("[{}] SSH test succeeded", server_model.name));
                    }
                    break;
                }
                ExecutionState::Error(server_uuid, e) => {
                    if let Some(server_model) = get_server(server_uuid) {
                        if let Some(entity) = server_model.entity {
                            if let Ok(server) = server_query.get(entity) {
                                commands.entity(server).insert(visualizer::component::server::ServerState::Error);
                            }
                        }
                        messages.push(format!("[{}] ERROR : {}", server_model.name, e));
                    }
                    break;
                }
            }
        }
    }
    for msg in messages {
        log.push(msg);
    }

}

#[cfg(test)]
mod alert_log_tests {
    use super::*;
    use visualizer::resource::metrics_history::AlertState;

    #[test]
    fn alert_panel_stacks_sections_and_fits_the_screen() {
        for height in [360.0, 800.0] {
            let ctx = egui::Context::default();
            let mut history = visualizer::resource::metrics_history::MetricsHistory::default();
            let mut open = true;
            let mut panel_rect = egui::Rect::NOTHING;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height))),
                ..Default::default()
            };
            let output = {
                let mut render = |input| ctx.run_ui(input, |ui| {
                    egui::Area::new("test_alerts".into()).anchor(egui::Align2::RIGHT_BOTTOM, [-250.0, -8.0]).show(ui.ctx(), |ui| {
                        panel_rect = alerts_panel(ui, &mut history, &[], &mut open, &mut AlertLog::default(), 360.0).rect;
                    });
                });
                let _ = render(input); // The first pass measures the area for anchoring.
                render(egui::RawInput::default())
            };
            assert!(panel_rect.width() < 400.0, "panel expanded horizontally: {panel_rect:?}");
            assert!(panel_rect.height() <= height, "panel exceeded screen height: {panel_rect:?}");
            let position = |label: &str| output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    (text.galley.job.text == label).then_some(text.pos)
                } else { None }
            });
            let header = position("Alerts").unwrap();
            let maximum = position("Maximum usage").unwrap();
            let current = position("Current alerts").unwrap();
            assert!(header.y < maximum.y && maximum.y < current.y,
                "alert sections were not stacked vertically");
            if height == 800.0 {
                let history = position("Alert history · this session").unwrap();
                assert!(current.y < history.y, "alert history was not below current alerts");
            }

            open = false;
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::Area::new("test_alerts".into()).anchor(egui::Align2::RIGHT_BOTTOM, [-250.0, -8.0]).show(ui.ctx(), |ui| {
                    panel_rect = alerts_panel(ui, &mut history, &[], &mut open, &mut AlertLog::default(), 125.0).rect;
                });
            });
            assert!(panel_rect.height() < 60.0, "collapsed panel was too tall: {panel_rect:?}");

            // Reopening from a collapsed, bottom-anchored area must allocate a
            // usable viewport instead of retaining the previous tiny height.
            open = true;
            let mut reopened_output = None;
            for _ in 0..3 {
                reopened_output = Some(ctx.run_ui(egui::RawInput::default(), |ui| {
                    egui::Area::new("test_alerts".into()).anchor(egui::Align2::RIGHT_BOTTOM, [-250.0, -8.0]).show(ui.ctx(), |ui| {
                        panel_rect = alerts_panel(ui, &mut history, &[], &mut open, &mut AlertLog::default(), 360.0).rect;
                    });
                }));
            }
            assert!(panel_rect.height() >= 260.0 && panel_rect.height() <= height,
                "reopened panel has an unusable height: {panel_rect:?}");
            let maximum_visible = reopened_output.unwrap().shapes.iter().any(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley.job.text == "Maximum usage" && shape.clip_rect.contains(text.pos)
                } else { false }
            });
            assert!(maximum_visible, "threshold settings should be visible when the panel opens");
        }
    }

    #[test]
    fn records_transitions_only_once_and_distinguishes_missing_data() {
        let mut log = AlertLog::default();
        let key = (Uuid::new_v4(), 0);
        for state in [AlertState::Normal, AlertState::Alert, AlertState::Alert, AlertState::Unavailable, AlertState::Unavailable, AlertState::Alert, AlertState::Normal] {
            log.observe(key, state, "Server", "CPU");
        }
        assert_eq!(log.events.iter().map(|event| event.status).collect::<Vec<_>>(),
            ["Threshold exceeded", "Unavailable", "Threshold exceeded", "Recovered"]);
    }

    #[test]
    fn clearing_history_preserves_active_state_and_records_future_changes() {
        let mut log = AlertLog::default();
        let key = (Uuid::new_v4(), 0);
        log.observe(key, AlertState::Alert, "Server", "CPU");
        log.clear_history();
        assert!(log.events.is_empty());
        log.observe(key, AlertState::Alert, "Server", "CPU");
        assert!(log.events.is_empty(), "an ongoing alert must not be logged twice");
        log.observe(key, AlertState::Normal, "Server", "CPU");
        assert_eq!(log.events.back().unwrap().status, "Recovered");
        log.observe(key, AlertState::Alert, "Server", "CPU");
        assert_eq!(log.events.back().unwrap().status, "Threshold exceeded");
    }

    #[test]
    fn alert_history_uses_available_width_with_and_without_events() {
        for with_events in [false, true] {
            let ctx = egui::Context::default();
            let mut log = AlertLog::default();
            if with_events {
                for _ in 0..20 {
                    log.observe((Uuid::new_v4(), 0), AlertState::Alert, "Server", "CPU");
                }
            }
            let mut available = 0.0;
            let mut history_rect = egui::Rect::NOTHING;
            for _ in 0..2 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_width(420.0);
                    available = ui.available_width();
                    history_rect = alert_history_panel(ui, &mut log);
                });
            }
            assert!(history_rect.width() >= available - 20.0,
                "history shrank to {}px of {available}px", history_rect.width());
        }
    }
}
