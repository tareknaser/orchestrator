use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerHealth {
    Starting,
    Healthy,
    Unhealthy,
    Dead,
}

pub struct Worker {
    pub id: usize,
    pub port: u16,
    pub health: WorkerHealth,
    pub process: Option<Child>,
    pub current_session: Option<String>,
    pub consecutive_failures: u32,
}

impl Worker {
    pub fn new(id: usize, port: u16) -> Self {
        Self {
            id,
            port,
            health: WorkerHealth::Starting,
            process: None,
            current_session: None,
            consecutive_failures: 0,
        }
    }

    pub fn is_available(&self) -> bool {
        self.health == WorkerHealth::Healthy && self.current_session.is_none()
    }
}

pub fn spawn_worker_process(port: u16, binary_path: &str) -> std::io::Result<Child> {
    Command::new(binary_path)
        .env("PORT", port.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
