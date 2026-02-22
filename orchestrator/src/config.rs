use clap::Parser;

#[derive(Parser, Debug, Clone)]
#[command(name = "orchestrator", about = "Steel Browser Session Orchestrator")]
pub struct Config {
    /// Port for the orchestrator to listen on
    #[arg(long, default_value = "8080")]
    pub port: u16,

    /// Number of worker instances to spawn
    #[arg(long, default_value = "15")]
    pub workers: usize,

    /// Base port for worker instances (workers get base_port, base_port+1, ...)
    #[arg(long, default_value = "3001")]
    pub base_port: u16,

    /// Session TTL in seconds
    #[arg(long, default_value = "60")]
    pub session_ttl_secs: u64,

    /// Health check interval in seconds
    #[arg(long, default_value = "5")]
    pub health_check_interval_secs: u64,

    /// Health check timeout in milliseconds
    #[arg(long, default_value = "2000")]
    pub health_check_timeout_ms: u64,

    /// Request timeout in milliseconds
    #[arg(long, default_value = "5000")]
    pub request_timeout_ms: u64,

    /// Path to the steel-browser binary
    #[arg(long, default_value = "./steel-browser")]
    pub binary_path: String,
}
