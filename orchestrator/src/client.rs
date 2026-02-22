use reqwest::Client;
use std::time::Duration;

pub fn build_client(timeout_ms: u64) -> Client {
    Client::builder()
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .expect("failed to build HTTP client")
}

pub fn worker_url(port: u16, path: &str) -> String {
    format!("http://127.0.0.1:{}{}", port, path)
}
