//! `everything-mcp` — an MCP (stdio) server that exposes full-disk file search
//! backed by a running Everything client.

mod everything;
mod mcp;

use rmcp::{transport::stdio, ServiceExt};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|arg| arg == "--selftest") {
        selftest();
        return Ok(());
    }

    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("everything-mcp {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    tracing::info!("starting everything-mcp on stdio");

    let service = mcp::EverythingServer::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

fn init_tracing() {
    // stdout is the MCP channel, every log line must go to stderr
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("everything_mcp=info,warn"));

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .with_ansi(false)
        .init();
}

/// manual smoke test, `everything-mcp --selftest`
fn selftest() {
    println!("== everything status ==");

    match everything::status() {
        Ok(status) => {
            println!("dll      : {}", status.dll_path.display());
            println!(
                "version  : {}",
                status
                    .version
                    .map(|(major, minor)| format!("{major}.{minor}"))
                    .unwrap_or_else(|| "unknown".into())
            );
            println!("db loaded: {:?}", status.db_loaded);
            println!("indexed  : {} items", status.total_items);
        }
        Err(err) => {
            println!("ERROR: {err}");
            return;
        }
    }

    println!();
    println!("== query: Everything.exe ==");

    let options = everything::QueryOptions {
        query: "Everything.exe".to_string(),
        max_results: 10,
        ..Default::default()
    };

    match everything::query(&options) {
        Ok(result) => {
            println!(
                "matches: {} (files {}, folders {})",
                result.total,
                result
                    .total_files
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "n/a".into()),
                result
                    .total_folders
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "n/a".into())
            );

            for item in &result.items {
                let kind = if item.is_dir { "dir " } else { "file" };

                println!(
                    "  [{kind}] {:>10}  {}{}",
                    everything::human_size(item.size),
                    item.full_path,
                    item.modified
                        .map(|ts| format!("  ({})", everything::format_unix_utc(ts)))
                        .unwrap_or_default()
                );
            }
        }
        Err(err) => println!("ERROR: {err}"),
    }
}
