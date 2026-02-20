mod permission;
mod pty_manager;
mod server;
mod state;
mod storage;

use anyhow::Result;
use clap::{Parser, Subcommand};
use codeck_core::config::DaemonConfig;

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

            // Print banner
            println!();
            println!("  Codeck Daemon v{}", env!("CARGO_PKG_VERSION"));
            println!("  WebSocket listening on ws://{}:{}", config.host, config.port);
            println!("  Database: {}", config.db_path);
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
    }

    Ok(())
}
