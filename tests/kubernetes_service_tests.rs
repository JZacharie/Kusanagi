//! Tests for Kubernetes service functionality
//!
//! Note: The following functions include 20-second timeouts to prevent hangs:
//! - get_services
//! - get_ingress
//! - get_storage (PVC list call)
//!
//! These timeouts are defensive improvements that require integration testing
//! with a real or mocked Kubernetes cluster to fully verify timeout behavior.
//! The tests below focus on the utility functions that can be unit tested.

#[cfg(test)]
mod tests {
    use kusanagi::domain::services::kubernetes_service;

    #[tokio::test]
    async fn test_parse_k8s_quantity() {
        let result = kubernetes_service::parse_k8s_quantity("1000m");
        assert_eq!(result, 1); // 1000 * 0.001 = 1

        let result = kubernetes_service::parse_k8s_quantity("500");
        assert_eq!(result, 500);

        let result = kubernetes_service::parse_k8s_quantity("2");
        assert_eq!(result, 2);

        let result = kubernetes_service::parse_k8s_quantity("1024Ki");
        assert_eq!(result, 1024 * 1024);

        let result = kubernetes_service::parse_k8s_quantity("1Mi");
        assert_eq!(result, 1024 * 1024);

        let result = kubernetes_service::parse_k8s_quantity("1.5Gi");
        assert_eq!(result, 1610612736);
    }

    #[tokio::test]
    async fn test_format_bytes() {
        let result = kubernetes_service::format_bytes(1024);
        assert_eq!(result, "1.00 KiB");

        let result = kubernetes_service::format_bytes(1048576);
        assert_eq!(result, "1.00 MiB");

        let result = kubernetes_service::format_bytes(1073741824);
        assert_eq!(result, "1.00 GiB");

        let result = kubernetes_service::format_bytes(0);
        assert_eq!(result, "0 B");
    }

    #[tokio::test]
    #[ignore = "requires live k8s cluster with ingress read RBAC"]
    async fn test_get_ingress_real() {
        kusanagi::init::setup_rustls();
        if let Ok(client) = kube::Client::try_default().await {
            let cache = kusanagi::AdvancedCache::new(std::time::Duration::from_secs(60));
            let kube_client = Some(std::sync::Arc::new(client));
            match kubernetes_service::get_ingress(&kube_client, &cache).await {
                Ok(val) => {
                    println!("SUCCESS: {}", val);
                }
                Err(err) => {
                    println!("ERROR: {}", err);
                    panic!("Failed to get ingress: {}", err);
                }
            }
        }
    }
}
