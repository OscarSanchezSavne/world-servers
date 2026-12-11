use bevy_egui::egui;
use crate::ui::{utilities::ProcessState, windows::workspace::workspace_window::WorkspaceWindow};

pub(crate) fn host_key_details(ui: &mut egui::Ui, prompt: &Option<crate::ui::utilities::HostKeyPrompt>) {
    let Some(challenge) = prompt.as_ref() else { return };
    ui.heading("Verify server identity");
    ui.label("Compare this fingerprint with a trusted source before accepting.");
    ui.label(format!("Server: {}", challenge.host));
    ui.label(format!("Key type: {}", challenge.algorithm));
    ui.add(egui::Label::new(egui::RichText::new(&challenge.fingerprint).monospace()).selectable(true));
}

pub(crate) fn host_key_actions(ui: &mut egui::Ui, prompt: &mut Option<crate::ui::utilities::HostKeyPrompt>) {
    let mut decision = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Reject").clicked() { decision = Some(false); }
        if ui.button("I verified this fingerprint — trust server").clicked() { decision = Some(true); }
    });
    if let Some(accepted) = decision {
        if let Some(challenge) = prompt.take() { let _ = challenge.response.send(accepted); }
    }
}

pub fn render(
    ui: &mut egui::Ui, window: &mut WorkspaceWindow
){
    egui::Area::new(egui::Id::new("modal_server_test_connection_view"))
        .fixed_pos(egui::Pos2::ZERO)
        .show(ui.ctx(), |ui| {
            let bg = ui.ctx().viewport_rect();
            ui.painter().rect_filled(bg, 0.0, egui::Color32::from_black_alpha(100));
        });


    let width = (ui.ctx().content_rect().width() - 32.0).clamp(200.0, 560.0);
    let height: f32 = if window.server_test_connection.host_key_prompt.is_some() { 260.0 } else { 200.0 };
    let height = height.min((ui.ctx().content_rect().height() - 40.0).max(100.0));

    egui::Window::new("Test Connection Server")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .title_bar(false)  // Oculta la X y la barra
        .fixed_size(egui::vec2(width, height))
        .max_height(height)
        .show(ui.ctx(), |ui| {
            ui.set_min_width(width - 16.0);
            let has_prompt = window.server_test_connection.host_key_prompt.is_some();
            if has_prompt || window.server_test_connection.process_state != ProcessState::Running {
                egui::Panel::bottom("server_test_actions")
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        ui.separator();
                        ui.add_space(6.0);
                        if has_prompt {
                            host_key_actions(ui, &mut window.server_test_connection.host_key_prompt);
                        } else {
                            let action = if window.server_test_connection.process_state == ProcessState::Done { "Accept" } else { "Close" };
                            if window.style.button(ui, action, 1.0).clicked() {
                                window.test_server_accept();
                            }
                        }
                    });
            }
            if has_prompt {
                egui::ScrollArea::vertical().max_height(ui.available_height()).show(ui, |ui| {
                    host_key_details(ui, &window.server_test_connection.host_key_prompt);
                });
                return;
            }

            if window.server_test_connection.process_state == ProcessState::Running{
                ui.ctx().request_repaint();
            }
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());
            egui::Frame::NONE
                .fill(egui::Color32::from_rgb(0, 0, 0))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {

                    if window.server_test_connection.process_state == ProcessState::Running {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Spinner::new()
                                    .size(12.0)
                            );
                            ui.label(
                                egui::RichText::new("Executing")
                                    .size(12.0)
                                    .monospace()
                            );
                        });
                        ui.add_space(10.0);
                    }else {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Log: ")
                                    .size(12.0)
                                    .monospace()
                            );
                        });
                        ui.add_space(10.0);
                    }

                    window.style.log_panel_with_max_height(
                        ui, &window.server_test_connection.process_log,
                        window.server_test_connection.process_state == ProcessState::Running,
                        (ui.available_height() - 45.0).max(20.0),
                    );

                    if ProcessState::Running != window.server_test_connection.process_state {
                        ui.separator();
                    }
                    if let ProcessState::ProcessError(error) = &window.server_test_connection.process_state {
                        window.style.error_panel(ui, error);
                    }


                });
        });

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_test_accept_remains_visible_with_long_log() {
        for height in [320.0, 600.0] {
            let ctx = egui::Context::default();
            let mut window = WorkspaceWindow::new();
            window.server_test_connection.process_state = ProcessState::Done;
            window.server_test_connection.process_log = (0..30).map(|n| format!("Log line {n}")).collect();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| render(ui, &mut window));
            let output = ctx.run_ui(egui::RawInput::default(), |ui| render(ui, &mut window));
            assert!(output.shapes.iter().any(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley.job.text == "Accept" && shape.clip_rect.contains(text.pos) && screen.contains(text.pos)
                } else { false }
            }), "Accept should remain visible at height {height}");
        }
    }
}
