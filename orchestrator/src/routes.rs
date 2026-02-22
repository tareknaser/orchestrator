use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use tracing::{error, info, warn};

use crate::client::{build_client, worker_url};
use crate::error::AppError;
use crate::session::SessionEntry;
use crate::state::AppState;
use crate::worker::{spawn_worker_process, WorkerHealth};

/// Mark a worker as dead and trigger an immediate background restart.
fn trigger_worker_restart(state: &AppState, worker_id: usize) {
    let state = state.clone();
    tokio::spawn(async move {
        let mut s = state.write().await;
        let binary_path = s.config.binary_path.clone();
        let worker = &mut s.workers[worker_id];

        // Only restart if still unhealthy/dead
        if worker.health != WorkerHealth::Healthy && worker.health != WorkerHealth::Starting {
            // Kill existing process
            if let Some(ref mut proc) = worker.process {
                let _ = proc.kill();
                let _ = proc.wait();
            }

            // Clean up session
            let sid = worker.current_session.take();
            let port = worker.port;
            let id = worker.id;

            worker.health = WorkerHealth::Starting;
            worker.consecutive_failures = 0;

            match spawn_worker_process(port, &binary_path) {
                Ok(child) => {
                    worker.process = Some(child);
                    info!("Immediate restart: worker {} on port {}", id, port);
                }
                Err(e) => {
                    error!("Failed to restart worker {}: {}", id, e);
                    worker.health = WorkerHealth::Dead;
                }
            }

            if let Some(sid) = sid {
                s.sessions.remove(&sid);
            }
        }
    });
}

pub async fn create_session(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Response, AppError> {
    let timeout_ms = {
        let s = state.read().await;
        s.config.request_timeout_ms
    };
    let client = build_client(timeout_ms);

    // Try up to 3 different workers
    for attempt in 0..3 {
        // Find an available worker
        let (worker_id, worker_port) = {
            let mut s = state.write().await;
            let found = s.workers.iter_mut().find(|w| w.is_available()).map(|w| {
                // Reserve with placeholder to prevent races
                w.current_session = Some("__pending__".to_string());
                (w.id, w.port)
            });

            match found {
                Some(info) => info,
                None => {
                    return Err(AppError::NoAvailableWorkers);
                }
            }
        };

        // Forward to worker
        let url = worker_url(worker_port, "/sessions");
        let result = client
            .post(&url)
            .header("Content-Type", "application/json")
            .body(body.clone())
            .send()
            .await;

        match result {
            Ok(resp) if resp.status().is_success() => {
                let resp_bytes = resp.bytes().await.map_err(|e| {
                    let state = state.clone();
                    let wid = worker_id;
                    tokio::spawn(async move {
                        let mut s = state.write().await;
                        s.workers[wid].current_session = None;
                    });
                    AppError::Internal(format!("failed to read worker response: {}", e))
                })?;

                // Parse the session ID from the response
                let session_data: serde_json::Value =
                    serde_json::from_slice(&resp_bytes).map_err(|e| {
                        let state = state.clone();
                        let wid = worker_id;
                        tokio::spawn(async move {
                            let mut s = state.write().await;
                            s.workers[wid].current_session = None;
                        });
                        AppError::Internal(format!("invalid worker response JSON: {}", e))
                    })?;

                let session_id = session_data["id"]
                    .as_str()
                    .ok_or_else(|| {
                        let state = state.clone();
                        let wid = worker_id;
                        tokio::spawn(async move {
                            let mut s = state.write().await;
                            s.workers[wid].current_session = None;
                        });
                        AppError::Internal("worker response missing 'id' field".to_string())
                    })?
                    .to_string();

                // Store session mapping — re-validate worker state since we released the lock
                {
                    let mut s = state.write().await;
                    let worker = &mut s.workers[worker_id];

                    // If the worker was restarted while we were waiting for the HTTP
                    // response, our session lives on a now-dead process. Discard and retry.
                    if worker.current_session.as_deref() != Some("__pending__") {
                        warn!(
                            "Worker {} was recycled during create (attempt {}), retrying",
                            worker_id, attempt
                        );
                        continue;
                    }

                    worker.current_session = Some(session_id.clone());
                    s.sessions
                        .insert(session_id, SessionEntry::new(worker_id, worker_port));
                }

                return Ok((
                    StatusCode::OK,
                    [("content-type", "application/json")],
                    resp_bytes,
                )
                    .into_response());
            }
            Ok(resp) => {
                let status = resp.status();
                warn!(
                    "Worker {} returned {} on create (attempt {})",
                    worker_id, status, attempt
                );
                {
                    let mut s = state.write().await;
                    s.workers[worker_id].current_session = None;
                    s.workers[worker_id].health = WorkerHealth::Unhealthy;
                }
                trigger_worker_restart(&state, worker_id);
                continue;
            }
            Err(e) => {
                error!(
                    "Worker {} request failed on create (attempt {}): {}",
                    worker_id, attempt, e
                );
                {
                    let mut s = state.write().await;
                    s.workers[worker_id].current_session = None;
                    s.workers[worker_id].health = WorkerHealth::Dead;
                }
                trigger_worker_restart(&state, worker_id);
                continue;
            }
        }
    }

    Err(AppError::NoAvailableWorkers)
}

pub async fn get_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Response, AppError> {
    let (worker_id, worker_port, timeout_ms) = {
        let s = state.read().await;
        let entry = s
            .sessions
            .get(&session_id)
            .ok_or(AppError::SessionNotFound)?;
        (
            entry.worker_id,
            entry.worker_port,
            s.config.request_timeout_ms,
        )
    };

    let client = build_client(timeout_ms);
    let url = worker_url(worker_port, &format!("/sessions/{}", session_id));

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let resp_bytes = resp.bytes().await.map_err(|e| {
                AppError::Internal(format!("failed to read worker response: {}", e))
            })?;

            // Update last_accessed
            {
                let mut s = state.write().await;
                if let Some(entry) = s.sessions.get_mut(&session_id) {
                    entry.touch();
                }
            }

            Ok((
                StatusCode::OK,
                [("content-type", "application/json")],
                resp_bytes,
            )
                .into_response())
        }
        Ok(resp) if resp.status() == StatusCode::NOT_FOUND => {
            // Worker doesn't have this session anymore — clean up our mapping
            {
                let mut s = state.write().await;
                if let Some(entry) = s.sessions.remove(&session_id) {
                    if let Some(w) = s.workers.get_mut(entry.worker_id) {
                        w.current_session = None;
                    }
                }
            }
            Err(AppError::SessionNotFound)
        }
        Ok(resp) => {
            let status = resp.status();
            Err(AppError::WorkerUnavailable(format!(
                "worker returned status {}",
                status
            )))
        }
        Err(e) => {
            // Worker is unreachable — mark unhealthy and restart
            {
                let mut s = state.write().await;
                s.workers[worker_id].health = WorkerHealth::Dead;
                if let Some(entry) = s.sessions.remove(&session_id) {
                    if let Some(w) = s.workers.get_mut(entry.worker_id) {
                        w.current_session = None;
                    }
                }
            }
            trigger_worker_restart(&state, worker_id);
            Err(AppError::WorkerUnavailable(format!(
                "worker request failed: {}",
                e
            )))
        }
    }
}

pub async fn delete_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Response, AppError> {
    let (worker_id, worker_port, timeout_ms) = {
        let s = state.read().await;
        let entry = s
            .sessions
            .get(&session_id)
            .ok_or(AppError::SessionNotFound)?;
        (
            entry.worker_id,
            entry.worker_port,
            s.config.request_timeout_ms,
        )
    };

    let client = build_client(timeout_ms);
    let url = worker_url(worker_port, &format!("/sessions/{}", session_id));

    match client.delete(&url).send().await {
        Ok(resp) if resp.status() == StatusCode::NO_CONTENT || resp.status().is_success() => {
            {
                let mut s = state.write().await;
                s.sessions.remove(&session_id);
                if let Some(w) = s.workers.get_mut(worker_id) {
                    w.current_session = None;
                }
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        Ok(resp) if resp.status() == StatusCode::NOT_FOUND => {
            {
                let mut s = state.write().await;
                s.sessions.remove(&session_id);
                if let Some(w) = s.workers.get_mut(worker_id) {
                    w.current_session = None;
                }
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        Ok(resp) => {
            let status = resp.status();
            Err(AppError::WorkerUnavailable(format!(
                "worker returned status {}",
                status
            )))
        }
        Err(_e) => {
            // Worker unreachable — clean up and restart
            {
                let mut s = state.write().await;
                s.sessions.remove(&session_id);
                if let Some(w) = s.workers.get_mut(worker_id) {
                    w.current_session = None;
                    w.health = WorkerHealth::Dead;
                }
            }
            trigger_worker_restart(&state, worker_id);
            // Still return 204 — session is effectively deleted
            Ok(StatusCode::NO_CONTENT.into_response())
        }
    }
}
