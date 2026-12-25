//! Pure Kubernetes formatting and quantity parsing utilities.

/// Parse a Kubernetes resource quantity string (e.g. `"500m"`, `"2Gi"`, `"100Mi"`) into base units.
pub fn parse_k8s_quantity(q: &str) -> u64 {
    let q = q.trim();
    if q.is_empty() {
        return 0;
    }

    let split_pos = q.find(|c: char| !c.is_numeric() && c != '.');
    let (num_str, suffix) = match split_pos {
        Some(pos) => q.split_at(pos),
        None => (q, ""),
    };

    let val = num_str.parse::<f64>().unwrap_or(0.0);
    let suffix = suffix.trim();

    let multiplier: f64 = match suffix {
        // Binary SI
        "Ki" | "ki" => 1024.0,
        "Mi" | "mi" => 1024.0 * 1024.0,
        "Gi" | "gi" => 1024.0 * 1024.0 * 1024.0,
        "Ti" | "ti" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "Pi" | "pi" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "Ei" | "ei" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        // Decimal SI
        "k" | "K" => 1000.0,
        "M" => 1000.0 * 1000.0,
        "g" | "G" => 1000.0 * 1000.0 * 1000.0,
        "t" | "T" => 1000.0 * 1000.0 * 1000.0 * 1000.0,
        "p" | "P" => 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0,
        "e" | "E" => 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0 * 1000.0,
        "m" => 0.001,
        "" => 1.0,
        _ => 1.0,
    };

    (val * multiplier) as u64
}

/// Format a byte count into human-readable binary SI units (`B`, `KiB`, `MiB`, `GiB`, ...).
pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut b = bytes as f64;
    let mut i = 0;
    while b >= 1024.0 && i < units.len() - 1 {
        b /= 1024.0;
        i += 1;
    }
    if b < 10.0 && i > 0 {
        format!("{:.2} {}", b, units[i])
    } else {
        format!("{:.1} {}", b, units[i])
    }
}

/// Calculate a short human-readable age (`12d`, `4h`, `15m`, `30s`) from a Kubernetes `Time`.
pub fn calculate_age_from_timestamp(
    ts: &k8s_openapi::apimachinery::pkg::apis::meta::v1::Time,
) -> String {
    let created_secs = ts.0.as_second();
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    let diff_secs = now_secs - created_secs;

    if diff_secs < 0 {
        return "0s".to_string();
    }

    let days = diff_secs / 86400;
    let hours = (diff_secs % 86400) / 3600;
    let minutes = (diff_secs % 3600) / 60;
    let seconds = diff_secs % 60;

    if days > 0 {
        format!("{}d", days)
    } else if hours > 0 {
        format!("{}h", hours)
    } else if minutes > 0 {
        format!("{}m", minutes)
    } else {
        format!("{}s", seconds)
    }
}
