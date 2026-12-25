// HTTP Controllers - Interface Layer
// Migrated from Actix-web to Axum

pub mod docs;
pub mod handlers;
pub mod helpers;
pub mod middleware;
pub mod response;
pub mod routes;

// A2UI handler module (routed directly in routes.rs)
pub mod a2ui_handlers;

// Re-export canonical business handlers for backward compatibility
pub use handlers::business::alert_handlers::get_alerts_handler;
pub use handlers::business::backup_handlers::{get_backups_handler, trigger_backup_handler};
pub use handlers::business::homeassistant_handlers::{
    get_automations_handler, get_devices_handler, get_sensors_handler,
};
pub use handlers::business::proxmox_handlers::{
    get_containers_handler, get_nodes_handler, get_vms_handler,
};
pub use handlers::business::security_handlers::{
    get_security_handler, get_security_report_handler, get_security_reports_handler,
    get_vulnerabilities_handler,
};
pub use handlers::business::weather_handlers::get_weather_handler;
