use std::sync::{Arc, Mutex};

use crate::core::server::manager::{self, Server};
use crate::core::{server};
use crate::ui::style_global::StyleGlobal;
use crate::ui::utilities::*;
use crate::ui::windows::utilities::states::confirm_state::ConfirmState;
use crate::ui::windows::workspace::states::server_form::{ServerForm, SshFormDefaults};
use crate::ui::windows::workspace::states::server_test_connection::ServerTestConnection;


pub struct WorkspaceWindow{
    pub style: StyleGlobal,
    pub server_form: ServerForm,
    pub servers: Vec<Server>,
    pub server_test_connection: ServerTestConnection,
    pub confirm: ConfirmState,
    pub operation_error: Option<String>,
    ssh_form_defaults: SshFormDefaults,
    action: Arc<Mutex<Vec<Action>>>,
}

enum Action {GetServers, Error(String)}
    
impl WorkspaceWindow {
    pub fn new() -> Self {
        Self{
            style: StyleGlobal::new(),
            server_form: ServerForm::new(),
            servers: server::manager::Server::get_servers(),
            server_test_connection: ServerTestConnection::new(),
            confirm: ConfirmState::new(),
            operation_error: None,
            ssh_form_defaults: SshFormDefaults::default(),
            action: Arc::new(Mutex::new(Vec::new()))
        }
    }

    pub fn open_server_new_form(&mut self) {
        self.server_form= ServerForm::with_ssh_defaults(&self.ssh_form_defaults);
        self.server_form.show= true;
        self.server_form.create= true;
    }

    pub fn open_server_edit_form(&mut self, server: Server) {
        self.server_form= ServerForm::from_server(server);
        self.server_form.show= true;
        self.server_form.create= false;
    }

    pub fn test_server(&mut self, server: Server) {
        let (sender, receiver) = std::sync::mpsc::channel::<ExecutionState>();
        self.server_test_connection.show= true;
        self.server_test_connection.execution_receiver= Some(receiver);
        self.server_test_connection.process_state= ProcessState::Running;
        server.async_test_ssh_connection(sender);
    }

    pub fn delete_server(&mut self, server: &Server) 
    {
        let server_clone= server.clone();
        let post_action= self.action.clone();
        self.confirm.open(
            format!("Are you sure you want to delete server {}?", server.server_name.trim())
            ,move ||{
                let action = match server_clone.delete() {
                    Ok(()) => Action::GetServers,
                    Err(error) => Action::Error(error),
                };
                post_action.lock().unwrap().push(action);
            }, 
            ||{}
        );
    }

    pub fn test_server_accept(&mut self) {
        self.server_test_connection= ServerTestConnection::new();
    }

    pub fn cancel_server_form(&mut self) {
        self.server_form= ServerForm::new();
        self.servers= manager::Server::get_servers();
    }

    pub fn save_server_form(&mut self){

        if self.server_form.server_port.parse::<u16>().is_err() {
            self.server_form.process_state = ProcessState::ValidateError("Enter a valid port between 1 and 65535".into());
            return;
        }

        let new_server= self.server_form.to_server();
        
        let validated = match new_server.validate() {
            Ok(v) => v,
            Err(e) => {
                self.server_form.process_state = ProcessState::ValidateError(e);
                return;
            }
        };

        self.ssh_form_defaults = self.server_form.ssh_defaults();

        let (sender, receiver) = std::sync::mpsc::channel::<ExecutionState>();
        self.server_form.process_state= ProcessState::Running;
        self.server_form.execution_receiver= Some(receiver);
        self.server_form.process_log= Vec::new();

        validated
            .set_execution_channel(sender)
            .save();

    }

    pub fn update_server_form(&mut self){

        if self.server_form.server_port.parse::<u16>().is_err() {
            self.server_form.process_state = ProcessState::ValidateError("Enter a valid port between 1 and 65535".into());
            return;
        }

        let new_server= self.server_form.to_server();
        
        let validated = match new_server.validate() {
            Ok(v) => v,
            Err(e) => {
                self.server_form.process_state = ProcessState::ValidateError(e);
                return;
            }
        };

        let (sender, receiver) = std::sync::mpsc::channel::<ExecutionState>();
        self.server_form.process_state= ProcessState::Running;
        self.server_form.execution_receiver= Some(receiver);
        self.server_form.process_log= Vec::new();

        validated
            .set_execution_channel(sender)
            .update();

    }

    pub fn process_actions(&mut self)
    {
        if let Ok(mut actions) = self.action.try_lock() {
            while let Some(item) = actions.pop() {
                match item {
                    Action::GetServers => {
                        self.servers = manager::Server::get_servers();
                    }
                    Action::Error(error) => self.operation_error = Some(error),
                }
            }
        }
    }

}
