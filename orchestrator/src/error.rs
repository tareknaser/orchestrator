use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug)]
pub enum AppError {
    NoAvailableWorkers,
    SessionNotFound,
    WorkerUnavailable(String),
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AppError::NoAvailableWorkers => (
                StatusCode::SERVICE_UNAVAILABLE,
                "no available workers".to_string(),
            ),
            AppError::SessionNotFound => (StatusCode::NOT_FOUND, "session not found".to_string()),
            AppError::WorkerUnavailable(msg) => (StatusCode::BAD_GATEWAY, msg),
            AppError::Internal(msg) => (StatusCode::INTERNAL_SERVER_ERROR, msg),
        };

        let body = axum::Json(json!({ "error": message }));
        (status, body).into_response()
    }
}
