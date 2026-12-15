//! `mute` — mute, list and unmute fleetwatch checks from a terminal, with no
//! browser session: the mute token grants the mute endpoints and nothing else
//! (`src/session.rs`, `Muter`). The token comes from `FLEETWATCH_MUTE_TOKEN`,
//! or on macOS the Keychain item `fleetwatch-mute-token`, as `board` takes its
//! read token. The server attributes each mute to the token's name and caps it
//! at a month.

use std::process::ExitCode;

use clap::Parser;
use serde_json::{Value, json};

const KEYCHAIN_ITEM: &str = "fleetwatch-mute-token";

/// Mutes a fleetwatch check, or lists or removes mutes.
#[derive(Parser)]
#[command(after_help = after_help())]
struct Cli {
    /// The check's source, e.g. `isis`.
    #[arg(required_unless_present_any = ["list", "remove"])]
    source: Option<String>,
    /// The check's collector, e.g. `picade-health`.
    #[arg(required_unless_present_any = ["list", "remove"])]
    collector: Option<String>,
    /// The check's label, e.g. `picade0: ssh`.
    #[arg(required_unless_present_any = ["list", "remove"])]
    label: Option<String>,
    /// How long, in days (the server caps a token's mute at 30).
    #[arg(long, default_value_t = 7)]
    days: u32,
    /// Why, shown beside the mute in fleetwatch.
    #[arg(long, required_unless_present_any = ["list", "remove"])]
    reason: Option<String>,
    /// List the live mutes instead.
    #[arg(long, conflicts_with = "remove")]
    list: bool,
    /// Remove the mute with this id instead.
    #[arg(long)]
    remove: Option<String>,
}

fn after_help() -> String {
    format!(
        "Auth: $FLEETWATCH_MUTE_TOKEN, else Keychain item `{KEYCHAIN_ITEM}`.\n\
         URL:  $FLEETWATCH_BASE_URL, else https://fleetwatch.xinutec.org"
    )
}

fn token() -> Result<String, String> {
    if let Ok(t) = std::env::var("FLEETWATCH_MUTE_TOKEN")
        && !t.trim().is_empty()
    {
        return Ok(t.trim().to_string());
    }
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-s", KEYCHAIN_ITEM, "-w"])
        .output()
        .map_err(|e| format!("no $FLEETWATCH_MUTE_TOKEN and `security` failed to run: {e}"))?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || t.is_empty() {
        return Err(format!(
            "no $FLEETWATCH_MUTE_TOKEN and no Keychain item `{KEYCHAIN_ITEM}`"
        ));
    }
    Ok(t)
}

async fn run(cli: Cli) -> Result<(), String> {
    let base = std::env::var("FLEETWATCH_BASE_URL")
        .unwrap_or_else(|_| "https://fleetwatch.xinutec.org".to_string());
    let base = base.trim_end_matches('/');
    let client =
        fleetwatch::http::client().map_err(|e| format!("building the HTTP client: {e}"))?;
    let token = token()?;
    let request = if cli.list {
        client.get(format!("{base}/api/mutes"))
    } else if let Some(id) = &cli.remove {
        client.delete(format!("{base}/api/mutes/{id}"))
    } else {
        client.post(format!("{base}/api/mutes")).json(&json!({
            "source": cli.source,
            "collector": cli.collector,
            "label": cli.label,
            "reason": cli.reason,
            "ttl_hours": cli.days.saturating_mul(24),
        }))
    };
    let resp = request
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("{base}: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(format!(
            "401: the mute token (Keychain `{KEYCHAIN_ITEM}`) was rejected"
        ));
    }
    if !status.is_success() {
        return Err(format!("{status}: {}", body.trim()));
    }
    if cli.list {
        let mutes: Vec<Value> =
            serde_json::from_str(&body).map_err(|e| format!("the mute list did not parse: {e}"))?;
        for m in &mutes {
            println!(
                "{}  {}/{} {:?}  until {}  by {}: {}",
                m["id"].as_str().unwrap_or("?"),
                m["source"].as_str().unwrap_or("?"),
                m["collector"].as_str().unwrap_or("?"),
                m["label"].as_str().unwrap_or("?"),
                m["expires_at"].as_str().unwrap_or("?"),
                m["created_by"].as_str().unwrap_or("?"),
                m["reason"].as_str().unwrap_or(""),
            );
        }
    } else if let Some(id) = &cli.remove {
        println!("removed {id}");
    } else {
        let m: Value =
            serde_json::from_str(&body).map_err(|e| format!("the new mute did not parse: {e}"))?;
        println!(
            "muted {}/{} {:?} until {} ({})",
            m["source"].as_str().unwrap_or("?"),
            m["collector"].as_str().unwrap_or("?"),
            m["label"].as_str().unwrap_or("?"),
            m["expires_at"].as_str().unwrap_or("?"),
            m["id"].as_str().unwrap_or("?"),
        );
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {e}", env!("CARGO_BIN_NAME"));
            ExitCode::from(2)
        }
    }
}
