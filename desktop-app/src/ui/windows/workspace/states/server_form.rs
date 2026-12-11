use std::sync::{mpsc::Receiver};

use uuid::Uuid;

use crate::{core::server::manager, ui::utilities::{ExecutionState, ProcessState}};

/// Non-secret connection choices reused when adding another server in this session.
#[derive(Clone, Default)]
pub struct SshFormDefaults {
    use_password: bool,
    private_key_path: String,
    use_passphrase: bool,
}

pub struct ServerForm{
    pub show: bool,
    pub show_tutorial: bool,
    pub create: bool,
    pub uuid: Option<Uuid>,
    pub server_name: String,
    pub server_ip: String,
    pub server_port: String,
    pub use_password: bool,
    pub password: String,
    pub ssh_user: String,
    pub private_key_path: String,
    pub use_passphrase: bool,
    pub passphrase: String,
    pub process_log: Vec<String>,
    pub process_state: ProcessState,
    pub execution_receiver: Option<Receiver<ExecutionState>>,
    pub host_key_prompt: Option<crate::ui::utilities::HostKeyPrompt>,
    pub key_file_receiver: Option<Receiver<Option<std::path::PathBuf>>>,
}


impl ServerForm {
    pub fn new() -> Self {
        Self {
            uuid: None,
            show: false,
            show_tutorial: false,
            create: true,
            server_name: "".to_string(),
            server_ip: "".to_string(),
            server_port: "22".to_string(),
            ssh_user: "".to_string(),
            use_password: false,
            password: "".to_string(),
            private_key_path: "".to_string(),
            use_passphrase: false,
            passphrase: "".to_string(),
            
            process_log: Vec::new(),
            process_state: ProcessState::Idle,
            execution_receiver: None,
            host_key_prompt: None,
            key_file_receiver: None,
        }
    }

    pub fn with_ssh_defaults(defaults: &SshFormDefaults) -> Self {
        let mut form = Self::new();
        form.use_password = defaults.use_password;
        form.private_key_path = defaults.private_key_path.clone();
        form.use_passphrase = defaults.use_passphrase;
        form
    }

    pub fn ssh_defaults(&self) -> SshFormDefaults {
        SshFormDefaults {
            use_password: self.use_password,
            private_key_path: self.private_key_path.clone(),
            use_passphrase: self.use_passphrase,
        }
    }
    
    pub fn to_server(&self)-> manager::Server
    {
        manager::Server{
            uuid: self.uuid,
            server_name: self.server_name.clone(),
            server_ip: self.server_ip.clone(),
            server_port: self.server_port.parse::<u16>().unwrap(),
            ssh_user: self.ssh_user.clone(),
            use_password: self.use_password,
            password: self.password.clone(),
            private_key_path: self.private_key_path.clone(),
            use_passphrase: self.use_passphrase,
            passphrase: self.passphrase.clone(),
        }
    }
    
    pub fn from_server(server: manager::Server)->  Self
    {
        Self { 
            uuid: server.uuid, 
            show: false, 
            show_tutorial: false,
            create: false, 
            server_name: server.server_name,
            server_ip: server.server_ip,
            server_port: server.server_port.to_string(),
            use_password: server.use_password,
            password: server.password,
            ssh_user: server.ssh_user,
            private_key_path: server.private_key_path,
            use_passphrase: server.use_passphrase,
            passphrase: server.passphrase,
            process_log: Vec::new(),
            process_state: ProcessState::Idle,
            execution_receiver: None,
            host_key_prompt: None,
            key_file_receiver: None,
        }
    }

    pub fn validate_state_execution(&mut self)
    {
        if self.process_state == ProcessState::Running {
            if let Some(ref rx) = self.execution_receiver {
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        ExecutionState::Message(_server_uuid, text) => self.process_log.push(text),
                        ExecutionState::HostKeyUnknown(_, prompt) => self.host_key_prompt = Some(prompt),
                        ExecutionState::Done(_) => {
                            self.process_state= ProcessState::Done;
                            break;
                        }
                        ExecutionState::Error(_server_uuid, e) => {
                            self.process_state= ProcessState::ProcessError(e);
                            break;
                        }
                    }
                }
            }

            if self.process_state != ProcessState::Running  {
                self.execution_receiver= None;
                self.host_key_prompt= None;
            }

        }


    }

}

#[cfg(test)]
mod tests {
    use super::ServerForm;

    #[test]
    fn new_server_reuses_only_non_secret_ssh_choices() {
        let mut previous = ServerForm::new();
        previous.use_password = true;
        previous.private_key_path = "/home/example/.ssh/id_ed25519".into();
        previous.use_passphrase = true;
        previous.password = "password".into();
        previous.passphrase = "passphrase".into();
        previous.server_name = "old server".into();
        previous.server_ip = "192.0.2.1".into();
        previous.ssh_user = "old user".into();

        let next = ServerForm::with_ssh_defaults(&previous.ssh_defaults());
        assert!(next.use_password);
        assert_eq!(next.private_key_path, "/home/example/.ssh/id_ed25519");
        assert!(next.use_passphrase);
        assert!(next.password.is_empty());
        assert!(next.passphrase.is_empty());
        assert!(next.server_name.is_empty());
        assert!(next.server_ip.is_empty());
        assert!(next.ssh_user.is_empty());
    }
}
