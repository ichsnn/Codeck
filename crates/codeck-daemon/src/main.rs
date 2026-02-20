use codeck_daemon::{discovery, pty_manager, server, state, storage};

use anyhow::Result;
use clap::{Parser, Subcommand};
use codeck_core::config::DaemonConfig;
use codeck_core::crypto;
use owo_colors::OwoColorize;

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

        /// Alias for --once (show QR-friendly code)
        #[arg(long, alias = "show-code")]
        show_code: bool,
    },

    /// Check daemon status
    Status,

    /// Manage configuration
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },

    /// Manage project directories
    Projects {
        #[command(subcommand)]
        action: ProjectAction,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Show all configuration values
    List,
    /// Get a specific config value
    Get { key: String },
    /// Set a config value
    Set { key: String, value: String },
}

#[derive(Subcommand)]
enum ProjectAction {
    /// List registered projects
    List,
    /// Add a project directory
    Add { path: String },
    /// Remove a project directory
    Remove { path: String },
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
            run_serve(port, project).await?;
        }

        Commands::Pair { once, show_code } => {
            run_pair(once || show_code).await?;
        }

        Commands::Status => {
            run_status().await;
        }

        Commands::Config { action } => {
            run_config(action);
        }

        Commands::Projects { action } => {
            run_projects(action);
        }
    }

    Ok(())
}

// ── Serve ───────────────────────────────────────────────────────

async fn run_serve(port: u16, project: Option<String>) -> Result<()> {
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
        eprintln!("  {} {e}", "FATAL:".red().bold());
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
                tracing::info!("mDNS broadcasting: _codeck._tcp.local.");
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

    // Print colored banner
    println!();
    println!(
        "  {} v{}",
        "Codeck Daemon".bold().cyan(),
        env!("CARGO_PKG_VERSION").bold()
    );
    println!(
        "  {} ws://{}:{}",
        "WebSocket".green(),
        config.host,
        config.port
    );
    println!("  {} {}", "Database".green(), config.db_path);
    if config.enable_mdns {
        println!("  {} _codeck._tcp.local.", "mDNS".green());
    }
    println!();
    println!(
        "  Run '{}' to get the pairing code.",
        "codeck-daemon pair".yellow()
    );
    println!("  {} for mobile client...", "Waiting".dimmed());
    println!();

    let app_state = state::AppState::new(config, db_storage);

    // Start WebSocket server with graceful shutdown
    tokio::select! {
        result = server::start_server(app_state.clone()) => {
            if let Err(e) = result {
                eprintln!("  {} {e}", "Error:".red().bold());
            }
        }
        _ = tokio::signal::ctrl_c() => {
            println!("\n  {} Shutting down...", "=>".dimmed());

            // 1. Cancel active PTY execution
            pty_manager::PtyManager::kill_active(&app_state).await;
            // 2. Signal server to stop + close all client channels
            app_state.shutdown().await;

            println!("  {} Goodbye!", "=>".dimmed());
        }
    }

    Ok(())
}

// ── Pair ────────────────────────────────────────────────────────

async fn run_pair(run_once: bool) -> Result<()> {
    let mut config = DaemonConfig::load().unwrap_or_else(|e| {
        tracing::warn!("failed to load config, using defaults: {e}");
        DaemonConfig::default()
    });

    // Ensure TOTP secret exists
    if config.totp_secret.is_none() {
        config.totp_secret = Some(crypto::generate_totp_secret());
        if let Err(e) = config.save() {
            eprintln!("  {} failed to save TOTP secret: {e}", "Warning:".yellow());
        }
    }

    let secret = config.totp_secret.as_ref().unwrap();

    loop {
        match crypto::generate_totp_code(secret) {
            Ok(code) => {
                println!();
                println!("  {}", "Codeck Pairing Code".bold().cyan());
                println!("  {}", "===================".dimmed());
                println!("  Code:  {}", code.bold().yellow());
                println!("  Enter this code in the Codeck mobile app.");
                if !run_once {
                    println!(
                        "  {}",
                        "(Refreshes every 30s — press Ctrl+C to exit)".dimmed()
                    );
                }
                println!();
            }
            Err(e) => {
                eprintln!("  {} {e}", "Error:".red().bold());
                std::process::exit(1);
            }
        }

        if run_once {
            break;
        }

        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    }

    Ok(())
}

// ── Status ──────────────────────────────────────────────────────

async fn run_status() {
    let config = DaemonConfig::load().unwrap_or_default();
    let addr = format!("127.0.0.1:{}", config.port);

    match tokio::net::TcpStream::connect(&addr).await {
        Ok(_) => {
            println!(
                "  {} Daemon is {}",
                "=>".dimmed(),
                "running".green().bold()
            );
            println!("     Port: {}", config.port);
            if let Ok(p) = DaemonConfig::config_path() {
                println!("     Config: {}", p.display());
            }
        }
        Err(_) => {
            println!(
                "  {} Daemon is {}",
                "=>".dimmed(),
                "not running".red().bold()
            );
            println!("     Expected port: {}", config.port);
        }
    }
}

// ── Config ──────────────────────────────────────────────────────

fn run_config(action: ConfigAction) {
    match action {
        ConfigAction::List => {
            let config = DaemonConfig::load().unwrap_or_default();
            match toml::to_string_pretty(&config) {
                Ok(s) => println!("{s}"),
                Err(e) => eprintln!("  {} {e}", "Error:".red().bold()),
            }
        }

        ConfigAction::Get { key } => {
            let config = DaemonConfig::load().unwrap_or_default();
            match toml::Value::try_from(&config) {
                Ok(value) => match value.get(&key) {
                    Some(v) => println!("{v}"),
                    None => eprintln!("  {} unknown key '{key}'", "Error:".red()),
                },
                Err(e) => eprintln!("  {} {e}", "Error:".red().bold()),
            }
        }

        ConfigAction::Set { key, value } => {
            let config = DaemonConfig::load().unwrap_or_default();
            let mut table = match toml::Value::try_from(&config) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("  {} {e}", "Error:".red().bold());
                    return;
                }
            };

            if let Some(existing) = table.get(&key) {
                let parsed = match existing {
                    toml::Value::Boolean(_) => match value.parse::<bool>() {
                        Ok(b) => toml::Value::Boolean(b),
                        Err(_) => {
                            eprintln!(
                                "  {} '{value}' is not a valid boolean (use true/false)",
                                "Error:".red()
                            );
                            return;
                        }
                    },
                    toml::Value::Integer(_) => match value.parse::<i64>() {
                        Ok(i) => toml::Value::Integer(i),
                        Err(_) => {
                            eprintln!("  {} '{value}' is not a valid integer", "Error:".red());
                            return;
                        }
                    },
                    _ => toml::Value::String(value),
                };

                table.as_table_mut().unwrap().insert(key.clone(), parsed);

                match table.try_into::<DaemonConfig>() {
                    Ok(new_config) => {
                        if let Err(e) = new_config.save() {
                            eprintln!("  {} failed to save config: {e}", "Error:".red());
                        } else {
                            println!("  {} {key} updated", "OK".green());
                        }
                    }
                    Err(e) => {
                        eprintln!("  {} invalid config after update: {e}", "Error:".red());
                    }
                }
            } else {
                eprintln!("  {} unknown key '{key}'", "Error:".red());
            }
        }
    }
}

// ── Projects ────────────────────────────────────────────────────

fn run_projects(action: ProjectAction) {
    let mut config = DaemonConfig::load().unwrap_or_default();

    match action {
        ProjectAction::List => {
            if config.project_paths.is_empty() {
                println!("  {}", "No projects registered.".dimmed());
            } else {
                for path in &config.project_paths {
                    println!("  {path}");
                }
            }
        }

        ProjectAction::Add { path } => {
            let abs = std::fs::canonicalize(&path)
                .map(|p| p.display().to_string())
                .unwrap_or(path);

            if config.project_paths.contains(&abs) {
                println!("  {} already registered", abs.dimmed());
            } else {
                config.project_paths.push(abs.clone());
                if let Err(e) = config.save() {
                    eprintln!("  {} failed to save config: {e}", "Error:".red());
                } else {
                    println!("  {} {abs}", "Added".green());
                }
            }
        }

        ProjectAction::Remove { path } => {
            let before = config.project_paths.len();
            config.project_paths.retain(|p| p != &path);

            if config.project_paths.len() < before {
                if let Err(e) = config.save() {
                    eprintln!("  {} failed to save config: {e}", "Error:".red());
                } else {
                    println!("  {} {path}", "Removed".green());
                }
            } else {
                eprintln!(
                    "  {} '{path}' not found in project list",
                    "Error:".red()
                );
            }
        }
    }
}
