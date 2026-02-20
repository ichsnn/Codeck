mod discovery;
mod permission;
mod pty_manager;
mod server;
mod session;
mod state;
mod storage;
mod watcher;

use anyhow::Result;
use clap::{Parser, Subcommand};
use codeck_core::config::DaemonConfig;
use codeck_core::crypto;

#[derive(Parser)]
#[command(name = "codeck-daemon", version, about = "Codeck relay daemon for Claude Code")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the daemon server (default)
    Serve {
        /// Port to listen on
        #[arg(short, long, default_value_t = 7878)]
        port: u16,

        /// Specific project path to open
        #[arg(long)]
        project: Option<String>,
    },

    /// Show pairing code for mobile app
    Pair {
        /// Print once and exit (default: refresh every 30s)
        #[arg(long)]
        once: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "codeck_daemon=info".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command.unwrap_or(Commands::Serve {
        port: 7878,
        project: None,
    }) {
        Commands::Serve { port, project } => {
            let mut config = DaemonConfig::load().unwrap_or_else(|e| {
                tracing::warn!("failed to load config, using defaults: {e}");
                DaemonConfig::default()
            });

            // Override port if specified
            config.port = port;

            // Add project path if specified
            if let Some(ref path) = project {
                if !config.project_paths.contains(path) {
                    config.project_paths.push(path.clone());
                }
            }

            // Ensure TOTP secret exists (generate if missing)
            if config.totp_secret.is_none() {
                config.totp_secret = Some(crypto::generate_totp_secret());
                if let Err(e) = config.save() {
                    tracing::warn!("failed to save TOTP secret to config: {e}");
                }
            }

            // Initialize storage
            let db_storage = storage::Storage::new(&config.db_path).unwrap_or_else(|e| {
                eprintln!("  FATAL: failed to open database: {e}");
                std::process::exit(1);
            });

            // Seed configured project paths into DB
            for path in &config.project_paths {
                let name = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());
                if let Err(e) = db_storage.save_project(path, &name) {
                    tracing::warn!("failed to seed project {path}: {e}");
                }
            }

            // Start mDNS broadcast (non-fatal if it fails)
            let _mdns_daemon = if config.enable_mdns {
                match discovery::start_mdns_broadcast(config.port) {
                    Ok(d) => {
                        println!("  mDNS broadcasting: _codeck._tcp.local.");
                        Some(d)
                    }
                    Err(e) => {
                        tracing::warn!("mDNS failed (non-fatal): {e}");
                        None
                    }
                }
            } else {
                None
            };

            // Print banner
            println!();
            println!("  Codeck Daemon v{}", env!("CARGO_PKG_VERSION"));
            println!(
                "  WebSocket listening on ws://{}:{}",
                config.host, config.port
            );
            println!("  Database: {}", config.db_path);
            println!("  Run 'codeck-daemon pair' to get the pairing code.");
            println!("  Waiting for mobile client...");
            println!();

            let state = state::AppState::new(config, db_storage);

            // Start WebSocket server with graceful shutdown
            tokio::select! {
                result = server::start_server(state) => {
                    if let Err(e) = result {
                        tracing::error!("server error: {e}");
                    }
                }
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!("shutting down...");
                    println!("\n  Shutting down gracefully...");
                }
            }
        }

        Commands::Pair { once } => {
            let mut config = DaemonConfig::load().unwrap_or_else(|e| {
                tracing::warn!("failed to load config, using defaults: {e}");
                DaemonConfig::default()
            });

            // Ensure TOTP secret exists
            if config.totp_secret.is_none() {
                config.totp_secret = Some(crypto::generate_totp_secret());
                if let Err(e) = config.save() {
                    eprintln!("Warning: failed to save TOTP secret: {e}");
                }
            }

            let secret = config.totp_secret.as_ref().unwrap();

            loop {
                match crypto::generate_totp_code(secret) {
                    Ok(code) => {
                        println!();
                        println!("  Codeck Pairing Code");
                        println!("  ===================");
                        println!("  Code:  {code}");
                        println!("  Enter this code in the Codeck mobile app.");
                        if !once {
                            println!("  (Refreshes every 30s — press Ctrl+C to exit)");
                        }
                        println!();
                    }
                    Err(e) => {
                        eprintln!("Error generating TOTP code: {e}");
                        std::process::exit(1);
                    }
                }

                if once {
                    break;
                }

                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        }
    }

    Ok(())
}
