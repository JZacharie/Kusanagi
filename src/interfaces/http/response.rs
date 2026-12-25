//! Standardized API response helpers.
//!
//! Every JSON endpoint should use these helpers to produce a consistent
//! envelope: `{ "success": true, "data": ... }` or `{ "success": false, "error": "..." }`.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::Value;

/// Standard API response envelope
#[derive(Debug, serde::Serialize)]
pub struct ApiResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Wrap a successful payload in the standard envelope.
///
/// Returns HTTP 200 with body `{ "success": true, "data": <value> }`.
pub fn api_success(data: Value) -> Response {
    Json(ApiResponse {
        success: true,
        data: Some(data),
        error: None,
    })
    .into_response()
}

/// Wrap an error in the standard envelope.
///
/// Returns the given HTTP status code with body `{ "success": false, "error": "<message>" }`.
pub fn api_error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ApiResponse {
            success: false,
            data: None,
            error: Some(message.into()),
        }),
    )
        .into_response()
}

/// Convert a fallible handler result into the standard JSON envelope.
///
/// Returns HTTP 200 with `{ "success": true, "data": <T> }` on `Ok`, or
/// HTTP 500 with `{ "success": false, "error": "<E>" }` on `Err`.
pub fn api_result<T, E>(result: Result<T, E>) -> Response
where
    T: serde::Serialize,
    E: std::fmt::Display,
{
    match result {
        Ok(data) => match serde_json::to_value(data) {
            Ok(value) => api_success(value),
            Err(e) => api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to serialize response: {}", e),
            ),
        },
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
