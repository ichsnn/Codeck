use anyhow::{Context, Result};
use mdns_sd::{ServiceDaemon, ServiceInfo};

/// Start broadcasting this daemon as an mDNS service on the local network.
///
/// Returns the `ServiceDaemon` handle — caller must keep it alive (dropping
/// it stops the broadcast). mDNS failure is non-fatal; the caller should
/// log a warning and continue.
pub fn start_mdns_broadcast(port: u16) -> Result<ServiceDaemon> {
    let service_type = "_codeck._tcp.local.";

    // Sanitize hostname: keep only alphanumeric and hyphens
    let raw_hostname =
        hostname::get().unwrap_or_else(|_| std::ffi::OsString::from("codeck-daemon"));
    let sanitized: String = raw_hostname
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let instance_name = if sanitized.is_empty() {
        "codeck-daemon".to_string()
    } else {
        sanitized
    };

    let version = env!("CARGO_PKG_VERSION");
    let properties = [
        ("version", version),
        ("protocol", "1"),
        ("hostname", &instance_name),
    ];

    let service_info = ServiceInfo::new(
        service_type,
        &instance_name,
        &instance_name,
        "",    // empty = auto-detect IP
        port,
        &properties[..],
    )
    .context("failed to create mDNS service info")?;

    let daemon = ServiceDaemon::new().context("failed to create mDNS daemon")?;
    daemon
        .register(service_info)
        .context("failed to register mDNS service")?;

    tracing::info!(
        service_type,
        instance_name,
        port,
        "mDNS service registered"
    );

    Ok(daemon)
}
