use bevy::{ecs::{component::Component, entity::Entity}, math::Vec3};
use uuid::Uuid;

#[derive(Component, Debug, Clone)]
pub struct Server{
    pub ip: String,
    pub name: String,
    pub external: bool,
    pub uuid: Option<Uuid>,
    pub entity: Option<Entity>,
    pub entity_cell: Option<Entity>,
    pub entity_disk_load: Option<Entity>,
    pub entity_cpu_load: Option<Entity>,
    pub entity_ram_load: Option<Entity>,
    pub position: Vec3,
    pub visible: bool,
}


#[derive(Component, Debug, PartialEq)]
pub enum ServerState {
    Connecting,
    Inline,
    Error,
}


#[derive(Component, Default)]
pub struct ServerReady{}


#[derive(Component, Default)]
pub struct ServerReadyMetrics{}


#[derive(Component, Default)]
pub struct ObtainingServerMetrics{}


#[derive(Component, Default, Debug)]
pub struct ServerMetrics{
    pub cpu: f32,
    pub ram: f32,
    pub disk: f32,
}

/// Physical memory last reported by the server, in bytes.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerCapacity {
    pub ram_total_bytes: u64,
}

#[derive(Component, Default, Debug)]
pub struct MetricStatus {
    pub last_success: Option<std::time::SystemTime>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum CaptureDirection {
    Connecting,
    Active,
    Error(String),
}

#[derive(Component, Debug)]
pub struct CaptureStatus {
    pub inbound: CaptureDirection,
    pub outbound: CaptureDirection,
}
