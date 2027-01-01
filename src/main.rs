use clap::{Parser, Subcommand};
use orbital::config::Config;
use orbital::{bot, db, seed};

#[derive(Parser)]
#[command(name = "orbital", about = "Orbital — themed verticals of people and their links")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve the site.
    Serve,
    /// Apply migrations and exit.
    Migrate,
    /// Create the starter verticals and the owner accounts (idempotent).
    Seed,
    /// Check every outbound link and record which ones still answer.
    CheckLinks {
        /// How many links to walk. Oldest-checked first.
        #[arg(long, default_value_t = 500)]
        limit: i64,
    },
    /// Forget anonymous visitors (and their lenses) who have not been seen in a while.
    Prune {
        /// Days of silence before a visitor is forgotten.
        #[arg(long, default_value_t = 180)]
        days: i64,
    },
    /// Check the things that break quietly: database, migrations, health, backup, link checker.
    Doctor,
    /// Add links to an existing member from a file: one URL per line, optional `| label`.
    Import {
        /// The member's handle, without the @.
        #[arg(long)]
        handle: String,
        /// The file to read.
        #[arg(long)]
        file: std::path::PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Replay the committed golden set and print the verdict. `--emit` writes a new seed list from the
    /// rows this database holds (a power-user command: the output names rankings, so it cannot be a route).
    Eval {
        /// Evaluate entities instead of member cards, against the committed entity golden set.
        #[arg(long)]
        entities: bool,
        /// Emit this many seeds from the newest sessions that clicked, instead of replaying the file.
        #[arg(long)]
        emit: Option<i64>,
        /// Which golden set to replay. Defaults to the committed one.
        #[arg(long, default_value = "eval/golden.json")]
        file: std::path::PathBuf,
    },
    /// Record today's rank for every member in every vertical.
    Snapshot {
        /// The day to file the snapshot under. Defaults to today; a date in the past is how a series is
        /// backfilled without editing rows by hand.
        #[arg(long)]
        as_of: Option<String>,
    },
    /// Print what the impression ceiling sees in the last 24 hours, and the tail the rotation will fill on
    /// a date and the day after — from the date alone, so two hosts can compare notes.
    Impressions {
        /// The date to print the rotation for. Defaults to today.
        #[arg(long)]
        date: Option<String>,
        /// Window for the long-tail share, in days (prints the share and the floor under it).
        #[arg(long)]
        days: Option<i64>,
    },
    /// Fill the entity substrate from imported shells and write a receipt (idempotent).
    Catalogue {
        #[arg(long)]
        dry_run: bool,
        /// Stage a partial backfill; omit for all shells.
        #[arg(long)]
        limit: Option<i64>,
    },
    /// Index the platform handles a pasted profile link resolves to (D65, derived, idempotent).
    Handles,
    /// Fill users.country / entities.country from the bio's "Based in XX." phrase (D71, idempotent).
    Countries,
    /// List candidate duplicate members: a numbered handle whose base exists with the same name (D76).
    Duplicates {
        #[arg(long, default_value_t = 20)]
        limit: i64,
        /// Only pairs that share at least this many identical link URLs.
        #[arg(long, default_value_t = 0)]
        min_shared: i64,
    },
    /// Import co-star pairs from `costars.py edges` (handle_a,handle_b,scenes,studios) as entity_edges (D77).
    Costars {
        #[arg(long)]
        file: std::path::PathBuf,
    },
    /// Merge a duplicate member into the canonical record (D76). Reports without writing unless --apply.
    Merge {
        /// The duplicate's handle, without the @.
        from: String,
        /// The record to keep, without the @.
        into: String,
        #[arg(long)]
        apply: bool,
    },
    /// Measure follower counts for one platform's queue (D68: bluesky, youtube).
    Followers {
        #[arg(long, default_value = "bluesky")]
        platform: String,
        #[arg(long, default_value_t = 500)]
        limit: i64,
    },
    /// Print the 30-day claim conversion snapshot that gates new imports (M3b).
    Claims {
        /// Window in days. Defaults to 30.
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// Review the append-only contribution/curation/moderation log (D60).
    Modlog {
        #[arg(long)]
        action: Option<String>,
        #[arg(long)]
        decision: Option<String>,
        #[arg(long)]
        q: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Remove one imported shell and everything that names it, in one transaction.
    Erase {
        /// The shell's handle, without the @.
        #[arg(long)]
        handle: String,
        /// Delete what the report found. Without it, this is a dry run.
        #[arg(long)]
        apply: bool,
    },
    /// Remove rows a smoke test left on a real database. Reports first; deletes only with `--apply`.
    Cleanup {
        /// Delete what the report found. Without it, this is a dry run.
        #[arg(long)]
        apply: bool,
    },
    /// Apply reviewed tag aliases to existing rows.
    Retag {
        #[arg(long)]
        dry_run: bool,
    },
    /// Fetch the page title and favicon for links that have none yet.
    FetchTitles {
        #[arg(long, default_value_t = 200)]
        limit: i64,
    },
    /// Render social cards into a directory (SVG always, PNG when rsvg-convert is installed).
    Og {
        #[arg(long, default_value = "static/og")]
        out: std::path::PathBuf,
        /// Only this handle.
        #[arg(long)]
        handle: Option<String>,
        /// Draw at most this many cards that do not exist yet (D70); 0 = every card.
        #[arg(long, default_value_t = 0)]
        limit: i64,
    },
    /// Bluesky bot and housekeeping.
    Bot {
        #[command(subcommand)]
        what: BotCmd,
    },
}

#[derive(Subcommand)]
enum BotCmd {
    /// Post up to three member spotlights.
    Spotlight {
        #[arg(long)]
        dry_run: bool,
    },
    /// Post the weekly top-5 roundup for one vertical (or today's rotation).
    Roundup {
        #[arg(long)]
        vertical: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Promote trust levels and prune old click events.
    Maintain,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "orbital=info,tower_http=warn".into()),
        )
        .init();

    let cfg = Config::from_env()?;
    match Cli::parse().cmd {
        Cmd::Prune { days } => {
            let pool = db::connect(&cfg).await?;
            let (visitors, weights) = orbital::store::prune_visitors(&pool, days).await?;
            println!("pruned {visitors} visitor profiles and {weights} preference rows");
        }
        Cmd::CheckLinks { limit } => {
            let pool = db::connect(&cfg).await?;
            let (checked, failing, skipped) = orbital::health::run(&pool, limit).await?;
            println!("checked {checked}, failing {failing}, skipped {skipped}");
        }
        Cmd::Migrate => {
            let pool = db::connect(&cfg).await?;
            db::migrate(&pool).await?;
            println!(
                "migrated; schema version {:?}",
                db::applied_version(&pool).await?
            );
        }
        Cmd::Seed => {
            let pool = db::connect(&cfg).await?;
            db::migrate(&pool).await?;
            let report = seed::seed(&pool).await?;
            if report.credentials.is_empty() {
                println!("seed: accounts already existed, nothing minted");
            } else {
                for (handle, password, role) in &report.credentials {
                    println!("seed: {handle} ({role}) password={password}");
                }
            }
        }
        Cmd::Bot { what } => {
            let state = orbital::build_state(cfg).await?;
            match what {
                BotCmd::Spotlight { dry_run } => {
                    bot::spotlight(&state.pool, &state.cfg, &state.http, dry_run).await?
                }
                BotCmd::Roundup { vertical, dry_run } => {
                    bot::roundup(
                        &state.pool,
                        &state.cfg,
                        &state.http,
                        vertical.as_deref(),
                        dry_run,
                    )
                    .await?
                }
                BotCmd::Maintain => bot::maintenance(&state.pool).await?,
            }
        }
        Cmd::Eval { entities, emit, file } => {
            let pool = db::connect(&cfg).await?;
            // `--entities` keeps the same CLI shape but never silently reuses the member golden set.
            let file = if entities && file.to_string_lossy() == "eval/golden.json" {
                std::path::PathBuf::from("eval/golden-entities.json")
            } else {
                file
            };
            match emit {
                Some(limit) => {
                    let golden = if entities {
                        orbital::eval::emit_entity_seeds(&pool, limit).await?
                    } else {
                        orbital::eval::emit_seeds(&pool, limit).await?
                    };
                    if let Some(parent) = file.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&file, golden.to_json())?;
                    println!("wrote {} seeds to {}", golden.seeds.len(), file.display());
                }
                None => {
                    let raw = std::fs::read_to_string(&file).map_err(|e| {
                        anyhow::anyhow!(
                            "{}: {e}. Run `orbital eval --emit 200` against the live rows first.",
                            file.display()
                        )
                    })?;
                    let golden = orbital::eval::Golden::from_json(&raw)?;
                    let report = if entities {
                        orbital::eval::run_entities(&pool, &golden).await?
                    } else {
                        orbital::eval::run(&pool, &golden).await?
                    };
                    println!("{}", report.sentence());
                    std::process::exit(report.exit_code());
                }
            }
        }
        Cmd::Catalogue { dry_run, limit } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::backfill_catalogue(&pool, limit, dry_run).await?;
        }
        Cmd::Duplicates { limit, min_shared } => {
            let pool = db::connect(&cfg).await?;
            let pairs = orbital::store::duplicate_candidates(&pool, limit, min_shared).await?;
            println!("{} candidate pair(s) (dup | base | name | links dup/base | tags dup/base | shared urls)", pairs.len());
            for p in pairs {
                println!(
                    "  {} | {} | {} | {}/{} | {}/{} | {} shared link(s)",
                    p.dup, p.base, p.display_name, p.dup_links, p.base_links, p.dup_tags, p.base_tags, p.shared_urls
                );
            }
        }
        Cmd::Costars { file } => {
            let pool = db::connect(&cfg).await?;
            let text = std::fs::read_to_string(&file)?;
            let mut rows: Vec<(String, String, f32)> = Vec::new();
            for line in text.lines() {
                let f: Vec<&str> = line.split(',').collect();
                if f.len() < 3 {
                    continue;
                }
                let Ok(scenes) = f[2].parse::<f32>() else { continue };
                rows.push((f[0].to_string(), f[1].to_string(), scenes));
            }
            // Chunked: a whole crawl is ~440k pairs and one ANY($1) over 880k handles is a query
            // the planner pays for once per call.
            let mut r = orbital::ops::CostarImport { rows: rows.len() as u64, ..Default::default() };
            for chunk in rows.chunks(25_000) {
                let c = orbital::ops::import_costars(&pool, chunk).await?;
                r.edges += c.edges;
                r.unknown_handle += c.unknown_handle;
                r.self_pairs += c.self_pairs;
            }
            let (edges, members) = orbital::ops::costar_edge_stats(&pool).await?;
            println!(
                "costars: {} row(s) read, {} edge(s) written, {} unknown handle(s), {} self pair(s); now {} co-star edge(s) over {} entities",
                r.rows, r.edges, r.unknown_handle, r.self_pairs, edges, members
            );
        }
        Cmd::Merge { from, into, apply } => {
            let pool = db::connect(&cfg).await?;
            let r = orbital::ops::merge_member(&pool, &from, &into, !apply).await?;
            println!(
                "{}merge {} -> {}: links +{}, tags +{}, secondaries +{}, handles moved {}, entity tags +{}, observations moved {}, entity {} -> {}",
                if r.dry_run { "dry-run " } else { "" },
                r.from, r.into, r.links_added, r.tags_added, r.secondaries_added, r.handles_moved,
                r.entity_tags_added, r.observations_moved,
                r.merged_entity.unwrap_or_else(|| "-".into()), r.keeper_entity.unwrap_or_else(|| "-".into())
            );
            if r.dry_run {
                println!("nothing written; pass --apply to commit");
            }
        }
        Cmd::Countries => {
            let pool = db::connect(&cfg).await?;
            let (users, entities) = orbital::store::backfill_countries(&pool).await?;
            println!("countries: {users} user(s), {entities} entity/entities filled");
        }
        Cmd::Followers { platform, limit } => {
            let pool = db::connect(&cfg).await?;
            let (measured, unavailable) =
                orbital::ops::refresh_followers(&pool, &platform, limit).await?;
            println!("followers ({platform}): {measured} measured, {unavailable} unavailable");
        }
        Cmd::Handles => {
            let pool = db::connect(&cfg).await?;
            let (sources, parsed, inserted) = orbital::ops::backfill_entity_handles(&pool).await?;
            println!("handles: {sources} source url(s), {parsed} profile(s), {inserted} new row(s)");
        }
        Cmd::Claims { days } => {
            let pool = db::connect(&cfg).await?;
            println!("{}", orbital::ops::claim_conversion(&pool, days).await?);
        }
        Cmd::Modlog { action, decision, q, limit } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::modlog(&pool, action.as_deref(), decision.as_deref(), q.as_deref(), limit).await?;
        }
        Cmd::Erase { handle, apply } => {
            let pool = db::connect(&cfg).await?;
            let report = orbital::ops::erase_shell(&pool, &handle, apply).await?;
            println!("erase {handle} (apply={apply}): {report}");
        }
        Cmd::Cleanup { apply } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::cleanup(&pool, apply).await?;
        }
        Cmd::Impressions { date, days } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::impressions(&pool, &cfg, date, days).await?;
        }
        Cmd::Doctor => {
            let pool = db::connect(&cfg).await?;
            let failed = orbital::ops::doctor(&pool, &cfg).await?;
            std::process::exit(failed.min(125) as i32);
        }
        Cmd::Import {
            handle,
            file,
            dry_run,
        } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::import_links(&pool, &handle, &file, dry_run).await?;
        }
        Cmd::Snapshot { as_of } => {
            let pool = db::connect(&cfg).await?;
            let when = match as_of {
                Some(day) => chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d")
                    .map_err(|e| anyhow::anyhow!("--as-of {day}: {e}"))?
                    .and_hms_opt(12, 0, 0)
                    .map(|naive| chrono::DateTime::from_naive_utc_and_offset(naive, chrono::Utc))
                    .ok_or_else(|| anyhow::anyhow!("--as-of {day}: not a valid day"))?,
                None => chrono::Utc::now(),
            };
            orbital::ops::snapshot(&pool, when).await?;
        }
        Cmd::Retag { dry_run } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::retag(&pool, dry_run).await?;
        }
        Cmd::FetchTitles { limit } => {
            let pool = db::connect(&cfg).await?;
            let http = reqwest::Client::builder()
                .user_agent(concat!("orbital/", env!("CARGO_PKG_VERSION")))
                .timeout(std::time::Duration::from_secs(10))
                .build()?;
            orbital::ops::fetch_titles(&pool, &http, limit).await?;
        }
        Cmd::Og { out, handle, limit } => {
            let pool = db::connect(&cfg).await?;
            orbital::ops::og(&pool, &out, handle.as_deref(), limit).await?;
        }
        Cmd::Serve => serve(cfg).await?,
    }
    Ok(())
}

async fn serve(cfg: Config) -> anyhow::Result<()> {
    let addr = cfg.bind_addr.clone();
    let state = orbital::build_state(cfg).await?;
    db::migrate(&state.pool).await?;
    let app = orbital::build_router(state).await;
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("orbital listening on {addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}
