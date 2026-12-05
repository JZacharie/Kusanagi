//! HTTP middleware for W3C `traceparent` extraction & AI-DLC span attributes (Issue #193).

use axum::{extract::Request, http::HeaderValue, middleware::Next, response::Response};
use opentelemetry::propagation::TextMapPropagator;
use opentelemetry_http::{HeaderExtractor, HeaderInjector};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// Header name for AI-DLC workflow correlation.
pub const AIDLC_WORKFLOW_ID_HEADER: &str = "x-aidlc-workflow-id";
/// Header name for AI-DLC bolt correlation.
pub const AIDLC_BOLT_ID_HEADER: &str = "x-aidlc-bolt-id";

/// Extract W3C `traceparent`/`tracestate` and `aidlc.workflow_id` / `aidlc.bolt_id`
/// from incoming HTTP requests, attach them to the request span, and propagate
/// `traceparent` on the HTTP response when a valid span context exists.
pub async fn trace_context_middleware(request: Request, next: Next) -> Response {
    let propagator = TraceContextPropagator::new();
    let parent_cx = propagator.extract(&HeaderExtractor(request.headers()));

    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();

    let workflow_id = request
        .headers()
        .get(AIDLC_WORKFLOW_ID_HEADER)
        .or_else(|| request.headers().get("aidlc-workflow-id"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();

    let bolt_id = request
        .headers()
        .get(AIDLC_BOLT_ID_HEADER)
        .or_else(|| request.headers().get("aidlc-bolt-id"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();

    let incoming_traceparent = request
        .headers()
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let span = tracing::info_span!(
        "http_request",
        otel.kind = "server",
        http.request.method = %method,
        url.path = %path,
        aidlc.workflow_id = %workflow_id,
        aidlc.bolt_id = %bolt_id,
        traceparent = %incoming_traceparent,
    );
    let _ = span.set_parent(parent_cx);

    let mut response = next.run(request).instrument(span.clone()).await;

    // Echo traceparent in response headers if active span has a valid OTel context
    let current_cx = span.context();
    let mut out_headers = axum::http::HeaderMap::new();
    propagator.inject_context(&current_cx, &mut HeaderInjector(&mut out_headers));
    if let Some(tp) = out_headers.get("traceparent") {
        if let Ok(val) = HeaderValue::from_bytes(tp.as_bytes()) {
            response.headers_mut().insert("traceparent", val);
        }
    } else if !incoming_traceparent.is_empty() {
        if let Ok(val) = HeaderValue::from_str(&incoming_traceparent) {
            response.headers_mut().insert("traceparent", val);
        }
    }

    response
}
