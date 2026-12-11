use std::{collections::VecDeque, sync::{Mutex, mpsc::{Receiver, Sender}}};

use bevy::ecs::resource::Resource;

use crate::ui::utilities::ExecutionState;

#[derive(Resource)]
pub struct LogBuffer {
    lines: VecDeque<String>,
    pub minimized: bool,
    pub search: String,
    pub errors_only: bool,
    pub rx: Mutex<Receiver<ExecutionState>>,
    pub tx: Sender<ExecutionState>,
}

impl Default for LogBuffer {
    
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<ExecutionState>();
        Self { 
            lines: VecDeque::new(),
            minimized: true,
            search: String::new(),
            errors_only: false,
            rx: Mutex::new(rx), 
            tx: tx
        }
    }
}

impl LogBuffer {
    pub fn push(&mut self, msg: impl Into<String>) {
        const MAX_LINES: usize = 500;
        if self.lines.len() == MAX_LINES { self.lines.pop_front(); }
        self.lines.push_back(msg.into());
    }
    
    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.lines.iter()
    }
}
