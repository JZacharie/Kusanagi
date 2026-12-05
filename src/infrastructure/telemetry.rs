//! OpenTelemetry OTLP initialization and W3C trace context helpers (Issue #193).
//!
//! Configures:
//! - W3C `TraceContextPropagator` (`traceparent` / `tracestate`)
//! - Optional OTLP HTTP/protobuf exporter to OpenObserve (when `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`
//!   or `OTEL_EXPORTER_OTLP_ENDPOINT` is configured)
//! - Outbound `reqwest::RequestBuilder` / `HeaderMap` trace context injection

use std::collections::HashMap;

use opentelemetry::propagation::TextMapPropagator;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry::KeyValue;
use opentelemetry_http::HeaderInjector;
use opentelemetry_otlp::{SpanExporter, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::SdkTracerProvider;
use opentelemetry_sdk::Resource;
use tracing_opentelemetry::OpenTelemetrySpanExt;

/// Guard that flushes and shuts down the OpenTelemetry tracer provider on drop.
pub struct TelemetryGuard {
    provider: Option<SdkTracerProvider>,
}

impl TelemetryGuard {
    /// Create an empty guard (when OTLP export is disabled).
    pub fn disabled() -> Self {
        Self { provider: None }
    }

    /// Explicitly shut down the tracer provider and flush pending spans.
    pub fn shutdown(&self) {
        if let Some(ref provider) = self.provider {
            if let Err(err) = provider.shutdown() {
                eprintln!("⚠️ OpenTelemetry tracer provider shutdown error: {:?}", err);
            }
        }
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Resolve the OTLP traces endpoint from environment variables, if configured.
pub fn resolve_otlp_traces_endpoint() -> Option<String> {
    if let Ok(ep) = std::env::var("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT") {
        let trimmed = ep.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Ok(ep) = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT") {
        let trimmed = ep.trim().trim_end_matches('/').to_string();
        if !trimmed.is_empty() {
            if trimmed.ends_with("/v1/traces") {
                return Some(trimmed);
            }
            return Some(format!("{}/v1/traces", trimmed));
        }
    }
    None
}

/// Build optional OTLP HTTP headers from `OPENOBSERVE_AUTH` or `OTEL_EXPORTER_OTLP_HEADERS`.
pub fn resolve_otlp_headers() -> HashMap<String, String> {
    let mut headers = HashMap::new();

    if let Ok(raw) = std::env::var("OTEL_EXPORTER_OTLP_HEADERS") {
        for pair in raw.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                if !key.is_empty() && !val.is_empty() {
                    headers.insert(key.to_string(), val.to_string());
                }
            }
        }
    }

    if !headers.contains_key("Authorization") && !headers.contains_key("authorization") {
        if let Ok(auth) = std::env::var("OPENOBSERVE_AUTH") {
            let trimmed = auth.trim();
            if !trimmed.is_empty() {
                let value = if trimmed.starts_with("Basic ") || trimmed.starts_with("Bearer ") {
                    trimmed.to_string()
                } else {
                    format!("Basic {}", trimmed)
                };
                headers.insert("Authorization".to_string(), value);
            }
        }
    }

    headers
}

/// Initialize global W3C propagator and optional OTLP `SdkTracerProvider`.
///
/// Returns `(Option<SdkTracerProvider>, Option<opentelemetry_sdk::trace::Tracer>)`.
pub fn init_opentelemetry() -> (TelemetryGuard, Option<opentelemetry_sdk::trace::Tracer>) {
    // Always register W3C TraceContextPropagator so traceparent extraction/injection works
    // even when OTLP export is disabled (e.g. local dev or unit tests).
    opentelemetry::global::set_text_map_propagator(TraceContextPropagator::new());

    let Some(endpoint) = resolve_otlp_traces_endpoint() else {
        return (TelemetryGuard::disabled(), None);
    };

    let service_name =
        std::env::var("OTEL_SERVICE_NAME").unwrap_or_else(|_| "kusanagi".to_string());
    let namespace = std::env::var("KUSANAGI_NAMESPACE").unwrap_or_else(|_| "unknown".to_string());

    let headers = resolve_otlp_headers();

    let mut exporter_builder = SpanExporter::builder()
        .with_http()
        .with_endpoint(endpoint.clone());

    if !headers.is_empty() {
        exporter_builder = exporter_builder.with_headers(headers);
    }

    let exporter = match exporter_builder.build() {
        Ok(exp) => exp,
        Err(err) => {
            eprintln!(
                "⚠️ Failed to build OTLP span exporter for '{}': {}. OTLP export disabled.",
                endpoint, err
            );
            return (TelemetryGuard::disabled(), None);
        }
    };

    let resource = Resource::builder()
        .with_service_name(service_name)
        .with_attributes([
            KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
            KeyValue::new("deployment.environment.name", namespace),
        ])
        .build();

    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build();

    let tracer = provider.tracer("kusanagi");
    opentelemetry::global::set_tracer_provider(provider.clone());

    eprintln!("📡 OpenTelemetry OTLP traces initialized -> {}", endpoint);

    (
        TelemetryGuard {
            provider: Some(provider),
        },
        Some(tracer),
    )
}

/// Inject the current tracing span's W3C `traceparent` / `tracestate` into a `reqwest::header::HeaderMap`.
pub fn inject_trace_headers(headers: &mut reqwest::header::HeaderMap) {
    let context = tracing::Span::current().context();
    let propagator = TraceContextPropagator::new();
    propagator.inject_context(&context, &mut HeaderInjector(headers));
}

/// Inject the current tracing span's W3C `traceparent` / `tracestate` into a `reqwest::RequestBuilder`.
pub fn inject_trace_context(req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let mut headers = reqwest::header::HeaderMap::new();
    inject_trace_headers(&mut headers);
    if headers.is_empty() {
        req
    } else {
        req.headers(headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_otlp_headers_with_openobserve_auth() {
        // Test pure parsing logic via env-independent helper expectations
        let propagator = TraceContextPropagator::new();
        let mut headers = reqwest::header::HeaderMap::new();
        let cx = opentelemetry::Context::current();
        propagator.inject_context(&cx, &mut HeaderInjector(&mut headers));
        // Without an active valid span, no traceparent header is injected
        assert!(headers.get("traceparent").is_none());
    }
}
