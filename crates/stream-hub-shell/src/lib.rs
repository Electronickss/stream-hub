use std::collections::BTreeMap;
use std::env;
use std::time::{Duration, Instant};

use chrono::{Datelike, Utc};
use tokio::runtime::Runtime;

use stream_hub_core::config::{self, Config};
use stream_hub_core::discovery::{self, ReqwestDiscoveryHttpClient};
use stream_hub_core::layout::{self, Display, LayoutMode, LayoutRecord, LayoutState, Rect};
use stream_hub_core::playback::{self, LaunchRequest, LaunchedPlayer, PlayerManager};
use stream_hub_core::reports;
use stream_hub_core::schedule::{
    self, ReqwestScheduleHttpClient, ScheduleProvider, ScheduleSnapshot,
};
use stream_hub_core::source::{self, Candidate};

pub fn run() -> Result<(), String> {
    run_with_args(&env::args().collect::<Vec<_>>())
}

pub fn run_with_args(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--smoke-test") {
        return smoke_test();
    }
    let displays = enumerate_displays()?;
    if displays.is_empty() {
        return Err("no displays are available".into());
    }
    eframe::run_native(
        "stream-hub",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| Ok(Box::new(App::new(displays.clone())?))),
    )
    .map_err(|error| error.to_string())
}

fn smoke_test() -> Result<(), String> {
    let (config, warnings) = config::load().map_err(|error| error.to_string())?;
    let state = layout::load_state().map_err(|error| error.to_string())?;
    state.validate().map_err(|error| error.to_string())?;
    println!(
        "smoke test ok: version {}, {} presets, {} layout records, {} warnings",
        config.version,
        config.source.enabled_presets.len(),
        state.records.len(),
        warnings.len()
    );
    Ok(())
}

fn enumerate_displays() -> Result<Vec<Display>, String> {
    let event_loop = winit::event_loop::EventLoop::new().map_err(|error| error.to_string())?;
    let mut displays = Vec::new();
    #[allow(deprecated)]
    event_loop
        .run(|_event, active| {
            if displays.is_empty() {
                let primary = active.primary_monitor();
                displays = active
                    .available_monitors()
                    .enumerate()
                    .map(|(index, monitor)| {
                        let size = monitor.size();
                        let position = monitor.position();
                        Display {
                            id: format!("display-{index}"),
                            name: monitor
                                .name()
                                .unwrap_or_else(|| format!("Display {}", index + 1)),
                            x: position.x,
                            y: position.y,
                            width: size.width,
                            height: size.height,
                            primary: primary.as_ref() == Some(&monitor),
                        }
                    })
                    .collect();
            }
            active.exit();
        })
        .map_err(|error| error.to_string())?;
    Ok(displays)
}

struct ActiveWindow {
    game_id: String,
    reason: String,
    player: String,
    launched: LaunchedPlayer,
}

struct App {
    runtime: Runtime,
    config: Config,
    games: Vec<schedule::Game>,
    candidates: Vec<Candidate>,
    warnings: Vec<String>,
    status: String,
    displays: Vec<Display>,
    selected_display: String,
    layout_state: LayoutState,
    players: PlayerManager,
    active: BTreeMap<String, ActiveWindow>,
    last_display_check: Instant,
}

impl App {
    fn new(displays: Vec<Display>) -> Result<Self, String> {
        let runtime = Runtime::new().map_err(|error| error.to_string())?;
        let (config, warnings) = config::load().map_err(|error| error.to_string())?;
        let layout_state = layout::load_state().map_err(|error| error.to_string())?;
        let layout_state = layout::resolve_disconnects(&layout_state, &displays);
        let selected_display = layout::primary_display(&displays)
            .map(|display| display.id.clone())
            .unwrap_or_default();
        let mut app = Self {
            runtime,
            players: PlayerManager::new(config.player.clone()),
            config,
            games: Vec::new(),
            candidates: Vec::new(),
            warnings,
            status: "Loading schedule and sources...".into(),
            displays,
            selected_display,
            layout_state,
            active: BTreeMap::new(),
            last_display_check: Instant::now(),
        };
        app.refresh();
        Ok(app)
    }

    fn refresh(&mut self) {
        match self.runtime.block_on(load_data(&self.config)) {
            Ok(loaded) => {
                self.games = loaded.games;
                self.candidates = loaded.candidates;
                self.warnings.extend(loaded.warnings);
                let stale = loaded.snapshot.is_stale();
                self.status = format!(
                    "Loaded {} games and {} candidates{}",
                    self.games.len(),
                    self.candidates.len(),
                    if stale { " (schedule is stale)" } else { "" }
                );
            }
            Err(error) => {
                self.status = format!("Could not load schedule or sources: {error}");
                self.games.clear();
                self.candidates.clear();
            }
        }
    }

    fn watch_game(&mut self, game_id: &str) {
        let chosen = match source::best_for_game(&self.candidates, game_id) {
            Some(candidate) => candidate.clone(),
            None => {
                self.status = format!(
                    "No healthy stream is available for {game_id}; other games remain playable"
                );
                return;
            }
        };
        let display = self
            .displays
            .iter()
            .find(|display| display.id == self.selected_display)
            .cloned()
            .or_else(|| layout::primary_display(&self.displays).cloned());
        let Some(display) = display else {
            self.status = "No display is available for playback".into();
            return;
        };
        let width = display.width.clamp(640, 1280);
        let height = display.height.clamp(360, 720);
        let requested = Rect {
            x: display.x + ((display.width.saturating_sub(width)) / 2) as i32,
            y: display.y + ((display.height.saturating_sub(height)) / 2) as i32,
            width,
            height,
        };
        let placed = layout::fit_to_display(requested, &display);
        let screen = self
            .displays
            .iter()
            .position(|candidate| candidate.id == display.id)
            .unwrap_or(0);
        let mut request = LaunchRequest::new(chosen.id.clone(), chosen.url.clone());
        request.player = chosen.player.clone();
        request.screen = Some(screen as i32);
        request.geometry = Some(playback::geometry_string(&placed));
        match self.players.launch(request) {
            Ok(launched) => {
                self.status = format!("Watching {} via {} — {}", game_id, chosen.id, chosen.reason);
                self.active.insert(
                    chosen.id.clone(),
                    ActiveWindow {
                        game_id: game_id.into(),
                        reason: chosen.reason.clone(),
                        player: launched.player.clone(),
                        launched,
                    },
                );
                self.upsert_layout_record(&chosen.id, &display.id);
                let _ = layout::save_state(&self.layout_state);
            }
            Err(error) => self.status = format!("Could not start playback: {error}"),
        }
    }

    fn stop_stream(&mut self, stream_id: &str) {
        if let Err(error) = self.players.stop(stream_id) {
            self.status = format!("Could not stop {stream_id}: {error}");
            return;
        }
        self.active.remove(stream_id);
        self.layout_state
            .records
            .retain(|record| record.stream_id != stream_id);
        let _ = layout::save_state(&self.layout_state);
        self.status = format!("Stopped {stream_id}");
    }

    fn upsert_layout_record(&mut self, stream_id: &str, display_id: &str) {
        if let Some(record) = self
            .layout_state
            .records
            .iter_mut()
            .find(|record| record.stream_id == stream_id)
        {
            record.display_id = display_id.into();
            record.mode = LayoutMode::PopOut;
            return;
        }
        self.layout_state.records.push(LayoutRecord {
            stream_id: stream_id.into(),
            mode: LayoutMode::PopOut,
            display_id: display_id.into(),
            tile: None,
        });
    }

    fn assign_display(&mut self, stream_id: &str, display_id: &str) {
        self.upsert_layout_record(stream_id, display_id);
        let _ = layout::save_state(&self.layout_state);
        self.status = format!("Assigned {stream_id} to {display_id}");
    }

    fn check_display_topology(&mut self) {
        if self.last_display_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_display_check = Instant::now();
        let Ok(displays) = enumerate_displays() else {
            return;
        };
        if displays == self.displays {
            return;
        }
        self.layout_state = layout::resolve_disconnects(&self.layout_state, &displays);
        if !displays
            .iter()
            .any(|display| display.id == self.selected_display)
        {
            self.selected_display = layout::primary_display(&displays)
                .map(|display| display.id.clone())
                .unwrap_or_default();
        }
        self.displays = displays;
        let _ = layout::save_state(&self.layout_state);
        self.status = "Display topology changed; stored layouts were reconciled".into();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.check_display_topology();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Games");
            ui.label(&self.status);
            if ui.button("Refresh schedule and sources").clicked() {
                self.refresh();
            }
            ui.separator();
            if self.games.is_empty() {
                ui.label("No games in the current schedule window.");
            }
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for game in self.games.clone() {
                        let label = format!(
                            "{} {} at {} — week {} {}",
                            game.gameday, game.away_team, game.home_team, game.week, game.game_type
                        );
                        if ui.button(label).clicked() {
                            self.watch_game(&game.game_id);
                        }
                    }
                });
            ui.separator();
            ui.heading("Active windows");
            if self.active.is_empty() {
                ui.label("No streams are playing.");
            }
            let display_ids: Vec<String> = self
                .displays
                .iter()
                .map(|display| display.id.clone())
                .collect();
            let active_ids: Vec<String> = self.active.keys().cloned().collect();
            for stream_id in active_ids {
                let Some(window) = self.active.get(&stream_id) else {
                    continue;
                };
                let game_id = window.game_id.clone();
                let reason = window.reason.clone();
                let player = window.player.clone();
                let endpoint = window.launched.endpoint.clone();
                let assigned = self
                    .layout_state
                    .records
                    .iter()
                    .find(|record| record.stream_id == stream_id)
                    .map(|record| record.display_id.clone())
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(format!("{game_id}: {stream_id} via {player}"));
                    if ui.button("Stop").clicked() {
                        self.stop_stream(&stream_id);
                    }
                });
                ui.label(format!("Why this stream: {reason}"));
                ui.label(format!("Player endpoint: {endpoint}"));
                egui::ComboBox::from_label(format!("Display for {game_id}"))
                    .selected_text(
                        self.displays
                            .iter()
                            .find(|display| display.id == assigned)
                            .map(|display| display.name.as_str())
                            .unwrap_or("unknown"),
                    )
                    .show_ui(ui, |ui| {
                        for id in &display_ids {
                            let name = self
                                .displays
                                .iter()
                                .find(|display| &display.id == id)
                                .map(|display| display.name.as_str())
                                .unwrap_or(id.as_str());
                            if ui.selectable_label(assigned == *id, name).clicked() {
                                self.assign_display(&stream_id, id);
                            }
                        }
                    });
            }
            ui.separator();
            ui.collapsing("Diagnostics", |ui| {
                for warning in &self.warnings {
                    ui.label(warning);
                }
                if self.warnings.is_empty() {
                    ui.label("No diagnostics.");
                }
            });
        });
    }
}

struct LoadedData {
    games: Vec<schedule::Game>,
    candidates: Vec<Candidate>,
    warnings: Vec<String>,
    snapshot: ScheduleSnapshot,
}

async fn load_data(config: &Config) -> Result<LoadedData, String> {
    let season = Utc::now().year() as u16;
    let http = ReqwestScheduleHttpClient::new(std::time::Duration::from_secs(
        config.schedule.timeout_seconds,
    ))
    .map_err(|error| error.to_string())?;
    let provider = schedule::NflScheduleProvider::with_defaults(
        http,
        config::cache_dir(),
        config.schedule.clone(),
    );
    let snapshot = provider
        .fetch_season(season)
        .await
        .map_err(|error| error.to_string())?;
    let mut warnings = Vec::new();
    let mut candidates = Vec::new();
    if let Some(path) = &config.source.path {
        if path.exists() {
            let load =
                source::load_file(path, &config.source).map_err(|error| error.to_string())?;
            warnings.extend(load.warnings);
            candidates.extend(load.candidates);
        } else {
            warnings.push(format!(
                "no source file at {path:?}; create one with the presets command"
            ));
        }
    } else {
        warnings.push("no source file configured; create one to add candidates".into());
    }
    let presets: Vec<_> = discovery::built_in_presets()
        .into_iter()
        .filter(|preset| config.source.enabled_presets.contains(&preset.id))
        .collect();
    if !presets.is_empty() {
        let http = ReqwestDiscoveryHttpClient::new(std::time::Duration::from_secs(
            config.schedule.timeout_seconds,
        ))
        .map_err(|error| error.to_string())?;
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
    let reports = reports::load().map_err(|error| error.to_string())?;
    reports::apply_to_candidates(&reports, &mut candidates);
    let mut matched = source::match_candidates(candidates, &snapshot.games, &mut warnings);
    source::rank_candidates(&mut matched);
    Ok(LoadedData {
        games: snapshot.games.clone(),
        candidates: matched,
        warnings,
        snapshot,
    })
}
