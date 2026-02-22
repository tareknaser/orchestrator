use std::time::Duration;

use tokio::time;
use tracing::{error, info, warn};

use crate::client::{build_client, worker_url};
use crate::config::Config;
use crate::state::AppState;
use crate::worker::{spawn_worker_process, Worker, WorkerHealth};

pub async fn initialize_pool(config: &Config) -> Vec<Worker> {
    let mut workers = Vec::with_capacity(config.workers);

    for i in 0..config.workers {
        let port = config.base_port + i as u16;
        let mut worker = Worker::new(i, port);

        match spawn_worker_process(port, &config.binary_path) {
            Ok(child) => {
                worker.process = Some(child);
                info!("Spawned worker {} on port {}", i, port);
            }
            Err(e) => {
                error!("Failed to spawn worker {} on port {}: {}", i, port, e);
                worker.health = WorkerHealth::Dead;
            }
        }

        workers.push(worker);
    }

    // Wait for workers to become healthy
    let client = build_client(2000);
    for worker in &mut workers {
        if worker.health == WorkerHealth::Dead {
            continue;
        }

        let mut healthy = false;
        for attempt in 0..20 {
            match client.get(worker_url(worker.port, "/health")).send().await {
                Ok(resp) if resp.status().is_success() => {
                    healthy = true;
                    info!(
                        "Worker {} healthy after {} attempts",
                        worker.id,
                        attempt + 1
                    );
                    break;
                }
                _ => {
                    time::sleep(Duration::from_millis(500)).await;
                }
            }
        }

        worker.health = if healthy {
            WorkerHealth::Healthy
        } else {
            error!("Worker {} failed to become healthy", worker.id);
            WorkerHealth::Dead
        };
    }

    workers
}

pub async fn health_check_loop(state: AppState) {
    let (interval_secs, timeout_ms, binary_path) = {
        let s = state.read().await;
        (
            s.config.health_check_interval_secs,
            s.config.health_check_timeout_ms,
            s.config.binary_path.clone(),
        )
    };

    let client = build_client(timeout_ms);
    let mut interval = time::interval(Duration::from_secs(interval_secs));

    loop {
        interval.tick().await;

        // Collect worker info under read lock
        let worker_info: Vec<(usize, u16, WorkerHealth)> = {
            let s = state.read().await;
            s.workers.iter().map(|w| (w.id, w.port, w.health)).collect()
        };

        let mut workers_to_restart = Vec::new();

        // Fire all health checks concurrently so a hung worker doesn't block others
        let mut health_futures = Vec::with_capacity(worker_info.len());
        for (id, port, _) in &worker_info {
            let client = client.clone();
            let url = worker_url(*port, "/health");
            let id = *id;
            health_futures.push(tokio::spawn(async move {
                let healthy = client
                    .get(&url)
                    .send()
                    .await
                    .map(|r| r.status().is_success())
                    .unwrap_or(false);
                (id, healthy)
            }));
        }

        let health_results: Vec<(usize, bool)> = {
            let mut results = Vec::with_capacity(health_futures.len());
            for fut in health_futures {
                match fut.await {
                    Ok(result) => results.push(result),
                    Err(_) => {} // JoinError — task panicked, skip
                }
            }
            results
        };

        // Apply results under a single write lock
        {
            let mut s = state.write().await;
            for (id, healthy) in health_results {
                let worker = &mut s.workers[id];
                if healthy {
                    if worker.health == WorkerHealth::Starting {
                        info!("Worker {} is now healthy", id);
                    }
                    worker.health = WorkerHealth::Healthy;
                    worker.consecutive_failures = 0;
                } else if worker.health != WorkerHealth::Starting {
                    worker.consecutive_failures += 1;
                    warn!(
                        "Worker {} health check failed ({} consecutive)",
                        id, worker.consecutive_failures
                    );

                    if worker.consecutive_failures >= 3 {
                        error!("Worker {} exceeded failure threshold, will restart", id);
                        workers_to_restart.push(id);
                    }
                }
            }
        }

        // Check process liveness
        {
            let mut s = state.write().await;
            for i in 0..s.workers.len() {
                let exited = if let Some(ref mut proc) = s.workers[i].process {
                    matches!(proc.try_wait(), Ok(Some(_)))
                } else {
                    false
                };

                if exited {
                    warn!("Worker {} process exited, will restart", i);
                    s.workers[i].process = None;
                    if !workers_to_restart.contains(&i) {
                        workers_to_restart.push(i);
                    }
                }
            }
        }

        // Restart workers that need it
        for id in workers_to_restart {
            let mut s = state.write().await;
            restart_worker(&mut s, id, &binary_path);
        }
    }
}

fn restart_worker(state: &mut crate::state::AppStateInner, worker_id: usize, binary_path: &str) {
    let worker = &mut state.workers[worker_id];

    // Kill existing process
    if let Some(ref mut proc) = worker.process {
        let _ = proc.kill();
        let _ = proc.wait();
    }

    // Clean up session
    let sid = worker.current_session.take();
    let port = worker.port;
    let id = worker.id;

    // Respawn
    worker.health = WorkerHealth::Starting;
    worker.consecutive_failures = 0;
    match spawn_worker_process(port, binary_path) {
        Ok(child) => {
            worker.process = Some(child);
            info!("Respawned worker {} on port {}", id, port);
        }
        Err(e) => {
            error!("Failed to respawn worker {}: {}", id, e);
            worker.health = WorkerHealth::Dead;
        }
    }

    // Clean up session from map
    if let Some(sid) = sid {
        state.sessions.remove(&sid);
        info!("Cleaned up session {} from restarted worker {}", sid, id);
    }
}

pub async fn session_reaper_loop(state: AppState) {
    let ttl_secs = {
        let s = state.read().await;
        s.config.session_ttl_secs
    };
    let ttl = Duration::from_secs(ttl_secs);
    let mut interval = time::interval(Duration::from_secs(5));

    loop {
        interval.tick().await;

        let now = std::time::Instant::now();
        let mut expired = Vec::new();

        {
            let mut s = state.write().await;
            let expired_ids: Vec<String> = s
                .sessions
                .iter()
                .filter(|(_, entry)| now.duration_since(entry.last_accessed) > ttl)
                .map(|(id, _)| id.clone())
                .collect();

            for sid in expired_ids {
                if let Some(entry) = s.sessions.remove(&sid) {
                    let worker_id = entry.worker_id;
                    let port = entry.worker_port;

                    if let Some(w) = s.workers.get_mut(worker_id) {
                        w.current_session = None;
                    }

                    expired.push((sid, port));
                }
            }
        }

        // Fire-and-forget DELETE to workers for expired sessions
        for (sid, port) in expired {
            info!("Reaped expired session {}", sid);
            let url = crate::client::worker_url(port, &format!("/sessions/{}", sid));
            tokio::spawn(async move {
                let client = build_client(2000);
                if let Err(e) = client.delete(&url).send().await {
                    warn!(
                        "Failed to DELETE expired session from worker on port {}: {}",
                        port, e
                    );
                }
            });
        }
    }
}
