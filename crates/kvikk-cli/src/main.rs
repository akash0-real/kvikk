mod api;
mod auth;
mod cli;
mod mcp;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use kvikk_core::KvikkStore;

#[derive(Parser)]
#[command(
    name = "kvikk",
    version,
    about = "Single-binary Scrum tool for humans and AI coding agents"
)]
struct Cli {
    /// Path to the SQLite database file
    #[arg(long, env = "KVIKK_DB", default_value = "kvikk.db", global = true)]
    db: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the embedded web server + REST API
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8080)]
        port: u16,
        /// Disable login requirement (only for local headless testing)
        #[arg(long, env = "KVIKK_NO_AUTH", default_value_t = false)]
        no_auth: bool,
    },
    /// Run the built-in MCP server over stdio for coding agents
    Mcp {
        /// Restrict MCP server to read-only tools (mitigates prompt injection)
        #[arg(long)]
        read_only: bool,
    },
    /// Print the next unleased todo ticket
    Next {
        #[arg(long)]
        json: bool,
    },
    /// Claim a ticket and move it to in_progress
    Start {
        key: String,
        #[arg(long, default_value = "human")]
        actor: String,
    },
    /// Check off a DoD item on a ticket
    Check {
        dod_id: String,
        #[arg(long)]
        proof: Option<String>,
        #[arg(long, default_value = "human")]
        actor: String,
    },
    /// File a new item into the Triage Inbox
    Triage {
        title: String,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// List active tickets in the default project
    List {
        #[arg(long)]
        status: Option<String>,
    },
    /// Create a new ticket directly from the terminal
    Create {
        title: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "medium")]
        priority: String,
    },
    /// Mark a ticket done
    Done { key: String },
    /// Create a consistent live SQLite WAL backup via VACUUM INTO
    Backup { dest: PathBuf },
    /// Export the entire workspace losslessly as JSON
    Export,
    /// Import a previously exported JSON workspace snapshot
    Import { file: PathBuf },
    /// Import issues from a Jira JSON export (converts Atlassian ADF to Markdown)
    ImportJira { file: PathBuf },
    /// Import issues from a Linear CSV export
    ImportLinear { file: PathBuf },
    /// Print an auto-generated async daily standup digest in Markdown
    Standup {
        #[arg(long, default_value_t = 24)]
        hours: i64,
    },
    /// Print version-synced instructions for coding agents
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
}

#[derive(Subcommand)]
enum SkillAction {
    /// Print the agent skill prompt to stdout
    Show,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    // Never log to stdout in MCP stdio mode (stdout is reserved for JSON-RPC frames).
    let is_mcp = matches!(cli.command, Commands::Mcp { .. });
    if !is_mcp {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "kvikk=info,tower_http=info".into()),
            )
            .with_writer(std::io::stderr)
            .init();
    }

    if let Commands::Skill {
        action: SkillAction::Show,
    } = cli.command
    {
        cli::print_skill();
        return Ok(());
    }

    let store = KvikkStore::open(&cli.db).await?;
    let default_project = store.ensure_default_project().await?;

    match cli.command {
        Commands::Serve {
            host,
            port,
            no_auth,
        } => {
            api::serve(store, &host, port, no_auth).await?;
        }
        Commands::Mcp { read_only } => {
            mcp::run_stdio(store, default_project.id, read_only).await?;
        }
        Commands::Next { json } => {
            cli::cmd_next(&store, &default_project.id, json).await?;
        }
        Commands::Start { key, actor } => {
            cli::cmd_start(&store, &key, &actor).await?;
        }
        Commands::Check {
            dod_id,
            proof,
            actor,
        } => {
            cli::cmd_check(&store, &dod_id, proof, &actor).await?;
        }
        Commands::Triage { title, description } => {
            cli::cmd_triage(&store, &default_project.id, title, description).await?;
        }
        Commands::List { status } => {
            cli::cmd_list(&store, &default_project.id, status.as_deref()).await?;
        }
        Commands::Create {
            title,
            description,
            priority,
        } => {
            cli::cmd_create(&store, &default_project.id, title, description, &priority).await?;
        }
        Commands::Done { key } => {
            cli::cmd_done(&store, &key).await?;
        }
        Commands::Backup { dest } => {
            store.backup_to(&dest).await?;
            println!("Backed up SQLite WAL database to {}", dest.display());
        }
        Commands::Export => {
            let dump = store.export_workspace().await?;
            println!("{}", serde_json::to_string_pretty(&dump)?);
        }
        Commands::Import { file } => {
            let raw = std::fs::read_to_string(&file)?;
            let dump: kvikk_core::WorkspaceExport = serde_json::from_str(&raw)?;
            let summary = store.import_workspace(dump).await?;
            println!(
                "Imported {} project(s), {} sprint(s), {} issue(s), {} DoD item(s)",
                summary.projects, summary.sprints, summary.issues, summary.dod_items
            );
        }
        Commands::ImportJira { file } => {
            let raw = std::fs::read_to_string(&file)?;
            let count = store.import_jira_json(&default_project.id, &raw).await?;
            println!(
                "Imported {count} Jira issue(s) into {}",
                default_project.key
            );
        }
        Commands::ImportLinear { file } => {
            let raw = std::fs::read_to_string(&file)?;
            let count = store.import_linear_csv(&default_project.id, &raw).await?;
            println!(
                "Imported {count} Linear issue(s) into {}",
                default_project.key
            );
        }
        Commands::Standup { hours } => {
            let digest = store.standup_digest(&default_project.id, hours).await?;
            print!("{}", digest.markdown);
        }
        Commands::Skill { .. } => unreachable!(),
    }

    Ok(())
}
