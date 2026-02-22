use std::time::Instant;

pub struct SessionEntry {
    pub worker_id: usize,
    pub worker_port: u16,
    pub last_accessed: Instant,
}

impl SessionEntry {
    pub fn new(worker_id: usize, worker_port: u16) -> Self {
        Self {
            worker_id,
            worker_port,
            last_accessed: Instant::now(),
        }
    }

    pub fn touch(&mut self) {
        self.last_accessed = Instant::now();
    }
}
