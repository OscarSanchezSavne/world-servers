use bevy_egui::egui;
use crate::{core::server::manager::CPU_METRIC_COMMAND, ui::{utilities::ProcessState, windows::workspace::workspace_window::WorkspaceWindow}};

pub fn render(
    ui: &mut egui::Ui, window: &mut WorkspaceWindow
){
    let mut open = true;
    egui::Area::new(egui::Id::new("modal_server_form_view"))
        .fixed_pos(egui::Pos2::ZERO)
        .show(ui.ctx(), |ui| {
            let bg = ui.ctx().viewport_rect();
            ui.painter().rect_filled(bg, 0.0, egui::Color32::from_black_alpha(100));
        });
        if window.server_form.show_tutorial {
            egui::Window::new("Server requirements")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .fixed_size(egui::vec2(650.0, 500.0))
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(650.0);

                    window.style.info_panel(ui, "Before registering a server",
                        "Verify the server meets these requirements."
                    );

                    window.style.line_space(ui);

                    // Dejamos espacio para los botones inferiores
                    let scroll_height = ui.available_height() - 45.0;

                    egui::ScrollArea::vertical()
                        .max_height(scroll_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {

                            // TCPDUMP
                            ui.label(
                                egui::RichText::new("1. Test tcpdump")
                                    .strong()
                                    .size(14.0)
                            );

                            ui.label("Must run without requesting a password:");

                            ui.add_space(4.0);

                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgb(8, 14, 22))
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(
r#"sudo -n tcpdump -i $(ip -o -4 route show to default | awk 'NR == 1 {print $5}') -nn -tt -l inbound and not port 22"#
                                            )
                                            .monospace()
                                            .size(11.0)
                                        )
                                        .selectable(true)
                                    );
                                });

                            window.style.line_space(ui);

                            // METRICS
                            ui.label(
                                egui::RichText::new("2. Test monitoring")
                                    .strong()
                                    .size(14.0)
                            );

                            ui.label("Verify CPU, memory and root filesystem usage:");

                            ui.add_space(4.0);

                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgb(8, 14, 22))
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!("{};\n{}", CPU_METRIC_COMMAND,
r#"free -b | awk '/Mem:/ {
    if ($2 > 0) {print "ram=" $3/$2; printf "ram_total=%.0f\n", $2}
    else {print "ram=unavailable"; print "ram_total=unavailable"}
}';
LC_ALL=C df -P -k / | awk '
NR == 2 && $2 ~ /^[0-9]+$/ && $3 ~ /^[0-9]+$/ && $2 > 0 && $3 <= $2 {
    print "disk=" $3 / $2; found=1;
}
END {if (!found) print "disk=unavailable"}'"#
                                            ))
                                            .monospace()
                                            .size(11.0)
                                        )
                                        .selectable(true)
                                    );
                                });

                            window.style.line_space(ui);

                            ui.separator();
                            window.style.line_space(ui);

                            // SUDO
                            ui.label(
                                egui::RichText::new("tcpdump asks for a password?")
                                    .strong()
                                    .size(14.0)
                            );

                            ui.label("Find its executable path:");
                            ui.add_space(4.0);

                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgb(8, 14, 22))
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new("command -v tcpdump")
                                                .monospace()
                                                .size(11.0)
                                        )
                                        .selectable(true)
                                    );
                                });

                            ui.add_space(6.0);

                            ui.label("Identify the SSH user and interface, then edit a sudoers file with visudo:");

                            ui.add_space(4.0);

                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgb(8, 14, 22))
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(
        r#"whoami
ip -o -4 route show to default | awk 'NR == 1 {print $5}'
sudo visudo -f /etc/sudoers.d/worldservers

# Replace USER, PATH, INTERFACE and PORT with the values for this server:
USER ALL=(root) NOPASSWD: PATH -i INTERFACE -nn -tt -l inbound and not port PORT
USER ALL=(root) NOPASSWD: PATH -i INTERFACE -nn -tt -l outbound and not port PORT"#
                                            )
                                            .monospace()
                                            .size(11.0)
                                        )
                                        .selectable(true)
                                    );
                                });

                            ui.add_space(4.0);

                            ui.label(
                                egui::RichText::new("Use the configured SSH port and grant only the two capture commands shown.")
                                .size(11.0)
                            );

                            window.style.line_space(ui);

                            ui.separator();
                            window.style.line_space(ui);

                            // INSTALL
                            ui.label(
                                egui::RichText::new("Missing packages?")
                                    .strong()
                                    .size(14.0)
                            );

                            ui.add_space(4.0);

                            egui::Frame::NONE
                                .fill(egui::Color32::from_rgb(8, 14, 22))
                                .corner_radius(4)
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(r#"apt-get update
apt-get install -y tcpdump iproute2 sudo"#
                                            )
                                            .monospace()
                                            .size(11.0)
                                        )
                                        .selectable(true)
                                    );
                                });
                        });

                    // Footer fijo
                    ui.separator();
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if window.style.button(ui, "Back to connection", 1.0).clicked() {
                            window.server_form.show_tutorial = false;
                        }
                    });
                });

            if !open {
                window.server_form.show_tutorial = false;
            }
    } else {
        let width = (ui.ctx().content_rect().width() - 32.0).clamp(200.0, 560.0);
        let mut height: f32 = 200.0;
        if matches!(window.server_form.process_state, ProcessState::Idle | ProcessState::ValidateError(_)) {
            height = 600.0;
        } else if window.server_form.host_key_prompt.is_some() {
            height = 260.0;
        }
        height = height.min((ui.ctx().content_rect().height() - 40.0).max(160.0));
        let title= if window.server_form.create {
            "Connect to a server"
        } else{
            "Edit Server"
        };

        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .title_bar(window.server_form.process_state != ProcessState::Running)  // Oculta la X y la barra
            .fixed_size(egui::vec2(width, height))
            .max_height(height)
            .show(ui.ctx(), |ui| {
                ui.set_min_width(width - 16.0);
                let has_host_key_prompt = window.server_form.host_key_prompt.is_some();
                let show_footer = has_host_key_prompt || window.server_form.process_state != ProcessState::Running;
                if show_footer {
                    egui::Panel::bottom("server_form_actions")
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| {
                            ui.separator();
                            ui.add_space(6.0);
                            if has_host_key_prompt {
                                super::modal_test_server_connection::host_key_actions(ui, &mut window.server_form.host_key_prompt);
                            } else if matches!(window.server_form.process_state, ProcessState::Idle | ProcessState::ValidateError(_)) {
                                ui.horizontal(|ui| {
                                    if window.style.button(ui, "Cancel", 2.0).clicked() {
                                        window.cancel_server_form();
                                    }
                                    let action = if window.server_form.create { "Connect and add" } else { "Update" };
                                    if window.style.button(ui, action, 1.0).clicked() {
                                        if window.server_form.create { window.save_server_form(); }
                                        else { window.update_server_form(); }
                                    }
                                });
                            } else if window.server_form.process_state == ProcessState::Done {
                                if window.style.button(ui, "Accept", 1.0).clicked() {
                                    window.cancel_server_form();
                                }
                            } else if matches!(window.server_form.process_state, ProcessState::ProcessError(_)) {
                                ui.horizontal(|ui| {
                                    if window.style.button(ui, "Cancel", 2.0).clicked() {
                                        window.cancel_server_form();
                                    }
                                    if window.style.button(ui, "Back", 1.0).clicked() {
                                        window.server_form.process_state = ProcessState::Idle;
                                    }
                                });
                            }
                        });
                }
                egui::ScrollArea::vertical().max_height(ui.available_height()).show(ui, |ui| {
                if has_host_key_prompt {
                    super::modal_test_server_connection::host_key_details(ui, &window.server_form.host_key_prompt);
                    return;
                }
                if matches!(window.server_form.process_state, ProcessState::Idle | ProcessState::ValidateError(_)) {
                    
                    let mut server_name = window.server_form.server_name.clone();

                    window.style.info_panel(ui, "SSH connection",
                        "Enter your server details. We will test the connection and add the server to this session.");
                    if ui.link("Server requirements and setup help").clicked() {
                        window.server_form.show_tutorial = true;
                    }
                    window.style.line_space(ui);

                    if window.style.text_input_with_hint(
                        ui, "Give your server a unique name", &mut server_name, "e.g., Production Server"
                    ).changed() {
                        window.server_form.server_name = server_name;
                    }
                    window.style.line_space(ui);

                    let mut server_ip = window.server_form.server_ip.clone();
                    if window.style.text_input_with_hint(
                        ui, "Enter server IP address", &mut server_ip, "e.g., 192.168.1.100"
                    ).changed() {
                        window.server_form.server_ip = server_ip;
                    }
                    window.style.line_space(ui);

                    let mut server_port = window.server_form.server_port.clone();
                    if window.style.text_input_with_hint(
                        ui, "Enter server Port", &mut server_port, ""
                    ).changed() {
                        if server_port.is_empty() || server_port.parse::<u16>().is_ok() {
                            window.server_form.server_port = server_port;
                        }
                    }
                    window.style.line_space(ui);

                    let mut ssh_user = window.server_form.ssh_user.clone();
                    if window.style.text_input_with_hint(
                        ui, "Username for connection", &mut ssh_user, "e.g., root or admin"
                    ).changed() {
                        window.server_form.ssh_user = ssh_user;
                    }
                    window.style.line_space(ui);


                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.selectable_value(&mut window.server_form.use_password, false, "Login with SSH key");
                            ui.selectable_value(&mut window.server_form.use_password, true, "Login with Password");
                        });
                    });
                    window.style.line_space(ui);

                    if window.server_form.use_password {
                        ui.label("Password for connection");
                        ui.add_sized([ui.available_width(), 28.0], egui::TextEdit::singleline(&mut window.server_form.password)
                            .password(true).hint_text("Enter your password"));
                        window.style.line_space(ui);

                    } else {
                        if let Some(receiver) = &window.server_form.key_file_receiver {
                            match receiver.try_recv() {
                                Ok(path) => {
                                    if let Some(path) = path {
                                        window.server_form.private_key_path = path.to_string_lossy().into_owned();
                                    }
                                    window.server_form.key_file_receiver = None;
                                }
                                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                    window.server_form.key_file_receiver = None;
                                }
                                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                            }
                        }
                        window.style.label(ui, "Path to your private SSH key");
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 90.0).max(80.0);
                            ui.add_sized([width, 28.0], egui::TextEdit::singleline(&mut window.server_form.private_key_path)
                                .hint_text("e.g., ~/.ssh/id_rsa or C:/Users/User/.ssh/id_rsa"));
                            if ui.add_enabled(window.server_form.key_file_receiver.is_none(), egui::Button::new("Browse…")).clicked() {
                                let (sender, receiver) = std::sync::mpsc::channel();
                                let ctx = ui.ctx().clone();
                                window.server_form.key_file_receiver = Some(receiver);
                                std::thread::spawn(move || {
                                    let path = rfd::FileDialog::new().set_title("Select your private SSH key").pick_file();
                                    let _ = sender.send(path);
                                    ctx.request_repaint();
                                });
                            }
                        });
                        window.style.line_space(ui);


                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.selectable_value(&mut window.server_form.use_passphrase, true, "SSH key with PassPhrase");
                                ui.selectable_value(&mut window.server_form.use_passphrase, false, "SSH key without PassPhrase");
                            });
                        });
                        window.style.line_space(ui);

                        if window.server_form.use_passphrase{
                            ui.label("Passphrase for your SSH key");
                            ui.add_sized([ui.available_width(), 28.0], egui::TextEdit::singleline(&mut window.server_form.passphrase)
                                .password(true).hint_text("Enter your SSH key passphrase"));
                            window.style.line_space(ui);
                        }

                    }

                    if let ProcessState::ValidateError(msg) = &window.server_form.process_state {
                        window.style.error_panel(ui, msg);
                    }

                } 
                
                if matches!(
                    &window.server_form.process_state, ProcessState::Running | ProcessState::ProcessError(_) | ProcessState::Done
                ) {
                    if window.server_form.process_state == ProcessState::Running{
                        ui.ctx().request_repaint();
                    }
                    ui.set_width(ui.available_width());
                    ui.set_height(ui.available_height());
                    egui::Frame::NONE
                        .fill(egui::Color32::from_rgb(0, 0, 0))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {

                            if window.server_form.process_state == ProcessState::Running {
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
                                ui, &window.server_form.process_log, 
                                window.server_form.process_state == ProcessState::Running,
                                (ui.available_height() - 45.0).max(20.0),
                            );

                            if let ProcessState::ProcessError(error) = &window.server_form.process_state {
                                window.style.error_panel(ui, error);
                            }
                        });
                }
                });
            });
            if !open {
                window.server_form.show = false;
            }
    }
}


/// Builds an example only from safe sudoers tokens, never from untrusted text
/// containing whitespace or sudoers metacharacters.
pub(crate) fn sudoers_token<'a>(value: Option<&'a str>, fallback: &'a str, path: bool) -> &'a str {
    match value.map(str::trim) {
        Some(value) if !value.is_empty() && value.bytes().all(|b|
            b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || (path && b == b'/')
        ) && (!path || value.starts_with('/')) => value,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sudoers_examples_reject_untrusted_metacharacters() {
        assert_eq!(sudoers_token(Some("forge"), "USER", false), "forge");
        assert_eq!(sudoers_token(Some("/usr/sbin/tcpdump"), "PATH", true), "/usr/sbin/tcpdump");
        assert_eq!(sudoers_token(Some("eth0, ALL"), "INTERFACE", false), "INTERFACE");
        assert_eq!(sudoers_token(Some("../tcpdump"), "PATH", true), "PATH");
    }

    #[test]
    fn completed_connection_accept_is_visible_at_different_window_sizes() {
        for height in [320.0, 600.0, 900.0] {
            let ctx = egui::Context::default();
            let mut window = WorkspaceWindow::new();
            window.server_form.create = true;
            window.server_form.process_state = ProcessState::Done;
            window.server_form.process_log = (0..30).map(|n| format!("Log line {n}")).collect();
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
    #[test]
    fn host_key_actions_remain_visible() {
        for height in [320.0, 600.0] {
            let ctx = egui::Context::default();
            let mut window = WorkspaceWindow::new();
            window.server_form.process_state = ProcessState::Running;
            let (response, _receiver) = std::sync::mpsc::channel();
            window.server_form.host_key_prompt = Some(crate::ui::utilities::HostKeyPrompt {
                host: "example.com".into(), algorithm: "ssh-ed25519".into(),
                fingerprint: "SHA256:test".into(), response,
            });
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| render(ui, &mut window));
            let output = ctx.run_ui(egui::RawInput::default(), |ui| render(ui, &mut window));
            assert!(output.shapes.iter().any(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    text.galley.job.text == "I verified this fingerprint — trust server"
                        && shape.clip_rect.contains(text.pos) && screen.contains(text.pos)
                } else { false }
            }), "host key approval should remain visible at height {height}");
        }
    }

}
