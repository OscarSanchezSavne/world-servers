use std::any::Any;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(PartialEq, Clone, Debug)]
pub enum ProcessState {
    Idle, Running, Done, ProcessError(String), ValidateError(String),
}

#[derive(Clone, Debug)]
pub enum ExecutionState {
    Message(Uuid, String), HostKeyUnknown(Uuid, HostKeyPrompt), Done(Uuid), Error(Uuid, String),
}

#[derive(Clone, Debug)]
pub struct HostKeyPrompt {
    pub host: String,
    pub algorithm: String,
    pub fingerprint: String,
    pub response: std::sync::mpsc::Sender<bool>,
}

#[derive(PartialEq, Clone, Debug)]
pub enum ServerMetrics {
    Done(Uuid, f32, f32, f32, Option<u64>), Error(Uuid, String, Option<u64>),
}


#[derive(PartialEq, Clone, Debug)]
pub enum ServerTraffic {
    Started(Uuid, bool), Activity(Uuid, TcpdumpPacket), Package(Uuid, TcpdumpPacket), Error(Uuid, bool, String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TcpdumpPacket {
    pub src_ip: String,
    pub dst_ip: String,
    pub size: u64,
    pub inbound: bool,
    pub internal: Option<bool>,
}


pub fn parse_error(e: Box<dyn Any + Send>) -> String {
    let msg = if let Some(s) = e.downcast_ref::<&str>() {
        s.trim().to_string()
    } else if let Some(s) = e.downcast_ref::<String>() {
        s.trim().to_string()
    } else {
        "Unknown error".to_string()
    };
    msg
}
