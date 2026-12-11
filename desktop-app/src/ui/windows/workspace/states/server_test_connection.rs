use std::sync::{mpsc::Receiver};

use crate::{ui::utilities::{ExecutionState, ProcessState}};

pub struct ServerTestConnection{
    pub show: bool,
    pub process_log: Vec<String>,
    pub process_state: ProcessState,
    pub execution_receiver: Option<Receiver<ExecutionState>>,
    pub host_key_prompt: Option<crate::ui::utilities::HostKeyPrompt>,
}


impl ServerTestConnection {
    pub fn new() -> Self {
        Self {
            show: false,
            process_log: Vec::new(),
            process_state: ProcessState::Idle,
            execution_receiver: None,
            host_key_prompt: None,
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
