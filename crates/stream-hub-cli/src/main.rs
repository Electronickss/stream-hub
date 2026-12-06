use std::fs;
use std::path::PathBuf;

use chrono::{NaiveDate, Utc};
use clap::{Parser, Subcommand, ValueEnum};
use stream_hub_core::config::{self, Config, LeagueFilter, SourceConfig};
use stream_hub_core::discovery::{self, ReqwestDiscoveryHttpClient};
use stream_hub_core::layout;
use stream_hub_core::playback::{LaunchRequest, PlayerManager};
use stream_hub_core::reports::{self, PresetTestReport, TestResult};
use stream_hub_core::schedule::{self, ReqwestScheduleHttpClient, ScheduleSnapshot};
use stream_hub_core::source;

fn parse_league(value: &str) -> Result<LeagueFilter, String> {
    LeagueFilter::parse(value)
        .ok_or_else(|| format!("invalid league {value:?}; expected nfl, cfb, or both"))
}

#[derive(Debug, Clone, ValueEnum)]
enum ReportResult {
    Pass,
    Fail,
}

#[derive(Debug, Parser)]
#[command(
    name = "stream-hub-cli",
    version,
    about = "Headless reference shell for stream-hub"
)]
struct Cli {
    /// Parse a local nflverse-style schedule CSV instead of fetching it.
    #[arg(long, global = true)]
    schedule_file: Option<PathBuf>,
    /// Load a local YAML source file instead of the configured path.
    #[arg(long, global = true)]
    source_file: Option<PathBuf>,
    /// Select which leagues to load: nfl, cfb, or both.
    #[arg(long, global = true, value_parser = parse_league)]
    league: Option<LeagueFilter>,
    /// Skip runtime aggregator discovery.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Games {
        #[arg(long, default_value_t = 2026)]
        season: u16,
        #[arg(long)]
        date: Option<NaiveDate>,
    },
    Candidates {
        game_id: String,
    },
    Play {
        game_id: String,
        #[arg(long)]
        candidate: Option<String>,
        #[arg(long)]
        once: bool,
    },
    Presets,
    Report {
        preset: String,
        #[arg(long, value_enum)]
        result: ReportResult,
        #[arg(long, default_value = "cli")]
        tester: String,
        #[arg(long, default_value = "")]
        notes: String,
    },
    Layout,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let schedule_file = cli.schedule_file;
    let source_file = cli.source_file;
    let offline = cli.offline;
    let (config, warnings) = config::load()?;
    let league = cli.league.unwrap_or(config.schedule.league_filter);
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    match cli.command {
        Command::Presets => {
            for preset in discovery::built_in_presets() {
                println!("{}\t{}\t{}", preset.id, preset.name, preset.landing_url);
            }
            Ok(())
        }
        Command::Layout => {
            let state = layout::load_state()?;
            for record in &state.records {
                println!(
                    "{}\t{:?}\t{}",
                    record.stream_id, record.mode, record.display_id
                );
            }
            Ok(())
        }
        Command::Report {
            preset,
            result,
            tester,
            notes,
        } => {
            let report = PresetTestReport {
                id: format!("report-{}", Utc::now().timestamp_millis()),
                preset,
                result: match result {
                    ReportResult::Pass => TestResult::Pass,
                    ReportResult::Fail => TestResult::Fail,
                },
                tester,
                notes,
                created_at: Utc::now(),
            };
            reports::record(report.clone())?;
            match reports::forward(&config, &report).await {
                Ok(reports::Delivery::Sent) => println!("report forwarded to operator"),
                Ok(reports::Delivery::NotConfigured) => {
                    println!("{}", serde_json::to_string(&report)?);
                    eprintln!(
                        "no operator endpoint configured; report printed for manual forwarding"
                    );
                }
                Err(error) => {
                    println!("{}", serde_json::to_string(&report)?);
                    eprintln!("report saved locally but could not be forwarded: {error}");
                }
            }
            Ok(())
        }
        Command::Games { season, date } => {
            let snapshot = load_schedule(schedule_file.as_deref(), &config, league, season).await?;
            print_schedule_status(&snapshot);
            let games = match date {
                Some(day) => snapshot.games_for_gameday(day),
                None => snapshot.games.iter().collect(),
            };
            for game in games {
                println!(
                    "{}\t{}\t{} at {}\tweek {} {}\t{}",
                    game.game_id,
                    game.gameday,
                    game.away_team,
                    game.home_team,
                    game.week,
                    game.game_type,
                    game.kickoff_utc
                        .with_timezone(&chrono_tz::US::Eastern)
                        .format("%H:%M %Z")
                );
            }
            Ok(())
        }
        Command::Candidates { game_id } => {
            let snapshot = load_schedule(schedule_file.as_deref(), &config, league, 2026).await?;
            print_schedule_status(&snapshot);
            let mut warnings = Vec::new();
            let mut candidates = load_candidates(
                source_file.as_deref(),
                offline,
                &config,
                &snapshot,
                &mut warnings,
            )
            .await?;
            stream_hub_core::source::rank_candidates(&mut candidates);
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            for candidate in candidates
                .iter()
                .filter(|candidate| candidate.game_id == game_id)
            {
                println!(
                    "{}\t{}\t{}\tpriority {}\thealth {:?}\t{}",
                    candidate.id,
                    candidate.label,
                    candidate.url,
                    candidate.priority,
                    candidate.health,
                    candidate.reason
                );
            }
            Ok(())
        }
        Command::Play {
            game_id,
            candidate,
            once,
        } => {
            let snapshot = load_schedule(schedule_file.as_deref(), &config, league, 2026).await?;
            print_schedule_status(&snapshot);
            let mut warnings = Vec::new();
            let mut candidates = load_candidates(
                source_file.as_deref(),
                offline,
                &config,
                &snapshot,
                &mut warnings,
            )
            .await?;
            stream_hub_core::source::rank_candidates(&mut candidates);
            for warning in warnings {
                eprintln!("warning: {warning}");
            }
            let chosen = match candidate {
                Some(id) => candidates
                    .iter()
                    .find(|candidate| candidate.id == id && candidate.eligible())
                    .ok_or("requested candidate is not available")?,
                None => source::best_for_game(&candidates, &game_id)
                    .ok_or("no healthy stream is available for that game")?,
            };
            println!("playing {} via {} ({})", game_id, chosen.id, chosen.reason);
            let manager = PlayerManager::new(config.player.clone());
            let mut request = LaunchRequest::new(chosen.id.clone(), chosen.url.clone());
            request.player = chosen.player.clone();
            let launched = manager.launch(request)?;
            println!("player {:?} argv {:?}", launched.player, launched.argv);
            if once {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                manager.stop(&launched.stream_id)?;
                println!("player stopped and reaped");
            } else {
                println!("press Ctrl+C to stop playback");
                tokio::signal::ctrl_c().await?;
                manager.stop_all();
            }
            Ok(())
        }
    }
}

async fn load_schedule(
    schedule_file: Option<&std::path::Path>,
    config: &Config,
    league: LeagueFilter,
    season: u16,
) -> Result<ScheduleSnapshot, Box<dyn std::error::Error>> {
    if let Some(path) = schedule_file {
        if league == LeagueFilter::Cfb {
            eprintln!(
                "warning: local schedule files contain NFL games only; --league cfb cannot be satisfied"
            );
        }
        let games = schedule::parse_nflverse_schedule(&fs::read(path)?)?
            .into_iter()
            .filter(|game| league.includes(&game.league))
            .collect();
        return Ok(ScheduleSnapshot {
            games,
            fetched_at: Utc::now(),
            cache_state: stream_hub_core::schedule::CacheState::Fresh,
            served_from_cache: false,
        });
    }
    let timeout = std::time::Duration::from_secs(config.schedule.timeout_seconds);
    let result = schedule::fetch_league_schedule_lazy(
        league,
        season,
        || {
            Ok(schedule::NflScheduleProvider::with_defaults(
                ReqwestScheduleHttpClient::new(timeout)?,
                config::cache_dir(),
                config.schedule.clone(),
            ))
        },
        || {
            Ok(schedule::CfbScheduleProvider::with_defaults(
                ReqwestScheduleHttpClient::new(timeout)?,
                config::cache_dir(),
                config.schedule.clone(),
            ))
        },
    )
    .await?;
    for warning in result.warnings {
        eprintln!("warning: {warning}");
    }
    Ok(result.snapshot)
}

fn print_schedule_status(snapshot: &ScheduleSnapshot) {
    eprintln!(
        "schedule fetched {} ago{}",
        format_duration(snapshot.age()),
        if snapshot.is_stale() { " (STALE)" } else { "" }
    );
}

fn format_duration(duration: std::time::Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h", seconds / 3600)
    }
}

async fn load_candidates(
    source_file: Option<&std::path::Path>,
    offline: bool,
    config: &Config,
    snapshot: &ScheduleSnapshot,
    warnings: &mut Vec<String>,
) -> Result<Vec<stream_hub_core::source::Candidate>, Box<dyn std::error::Error>> {
    let limits = SourceConfig {
        path: source_file
            .map(PathBuf::from)
            .or_else(|| config.source.path.clone()),
        ..config.source.clone()
    };
    let mut candidates = Vec::new();
    if let Some(path) = &limits.path {
        if path.exists() {
            let load = source::load_file(path, &limits)?;
            warnings.extend(load.warnings);
            candidates.extend(load.candidates);
        } else {
            warnings.push(format!(
                "no source file at {path:?}; create one with `stream-hub-cli presets` guidance"
            ));
        }
    } else {
        warnings.push("no source file configured; create one or enable a preset".into());
    }
    if !offline {
        let presets: Vec<_> = discovery::built_in_presets()
            .into_iter()
            .filter(|preset| config.source.enabled_presets.contains(&preset.id))
            .collect();
        if !presets.is_empty() {
            let http = ReqwestDiscoveryHttpClient::new(std::time::Duration::from_secs(
                config.schedule.timeout_seconds,
            ))?;
            let mut discovered = discovery::discover(
                &presets,
                &snapshot.games,
                &http,
                config.schedule.max_response_bytes,
            )
            .await;
            discovery::health_check(
                &mut discovered.candidates,
                &http,
                config.schedule.max_response_bytes,
                &mut discovered.warnings,
            )
            .await;
            warnings.extend(discovered.warnings);
            candidates.extend(discovered.candidates);
        }
    }
    let reports = reports::load()?;
    reports::apply_to_candidates(&reports, &mut candidates);
    let mut matched = source::match_candidates(candidates, &snapshot.games, warnings);
    stream_hub_core::source::rank_candidates(&mut matched);
    Ok(matched)
}
