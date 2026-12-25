//! GitHub pipelines monitoring handler.

use crate::domain::services::github_service;
use crate::interfaces::http::response::{api_error, api_success};
use axum::response::IntoResponse;

pub async fn github_pipelines_handler() -> impl IntoResponse {
    match github_service::get_last_pipelines().await {
        Ok(data) => api_success(data),
        Err(e) => api_error(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("GitHub API error: {}", e),
        ),
    }
}
