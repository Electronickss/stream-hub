use std::collections::BTreeMap;
use std::env;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local, Utc};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use tokio::runtime::Runtime;

use stream_hub_core::config::{self, Config};
use stream_hub_core::discovery::{self, ReqwestDiscoveryHttpClient};
use stream_hub_core::layout::{
    self, Display, LayoutMode, LayoutRecord, LayoutState, Placement, PlacementStatus, Rect,
    WindowBackendKind,
};
use stream_hub_core::mpv_ipc;
use stream_hub_core::playback::{self, LaunchRequest, LaunchedPlayer, PlayerManager};
use stream_hub_core::reports;
use stream_hub_core::schedule::{
    self, ReqwestScheduleHttpClient, ScheduleProvider, ScheduleSnapshot,
};
use stream_hub_core::source::{self, Candidate, ChannelKind};

pub fn run() -> Result<(), String> {
    run_with_args(&env::args().collect::<Vec<_>>())
}

pub fn run_with_args(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--smoke-test") {
        return smoke_test();
    }
    eframe::run_native(
        "stream-hub",
        eframe::NativeOptions::default(),
        Box::new(move |cc| {
            let native_display = native_display_from_creation_context(cc);
            Ok(Box::new(App::new(Vec::new(), native_display)?))
        }),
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

fn displays_from_frame(frame: &eframe::Frame) -> Vec<Display> {
    let Some(window) = frame.winit_window() else {
        return Vec::new();
    };
    let primary = window.primary_monitor();
    window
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
        .collect()
}

#[derive(Debug, Clone)]
enum NativeDisplay {
    Win32,
    AppKit,
    Xlib(NonNull<c_void>),
    X11Unavailable,
    Wayland,
    Unknown,
}

impl NativeDisplay {
    fn kind(&self) -> WindowBackendKind {
        match self {
            Self::Win32 => WindowBackendKind::Win32,
            Self::AppKit => WindowBackendKind::AppKit,
            Self::Xlib(_) | Self::X11Unavailable => WindowBackendKind::X11,
            Self::Wayland => WindowBackendKind::Wayland,
            Self::Unknown => WindowBackendKind::Unknown,
        }
    }

    fn can_place(&self) -> bool {
        matches!(self, Self::Win32 | Self::AppKit | Self::Xlib(_))
    }
}

pub fn window_backend_kind_from_raw(handle: &RawDisplayHandle) -> WindowBackendKind {
    match handle {
        RawDisplayHandle::Windows(_) => WindowBackendKind::Win32,
        RawDisplayHandle::AppKit(_) => WindowBackendKind::AppKit,
        RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => WindowBackendKind::X11,
        RawDisplayHandle::Wayland(_) => WindowBackendKind::Wayland,
        _ => WindowBackendKind::Unknown,
    }
}

fn native_display_from_raw(handle: &RawDisplayHandle) -> NativeDisplay {
    match handle {
        RawDisplayHandle::Windows(_) => NativeDisplay::Win32,
        RawDisplayHandle::AppKit(_) => NativeDisplay::AppKit,
        RawDisplayHandle::Xlib(xlib) => match xlib.display {
            Some(display) => NativeDisplay::Xlib(display),
            None => NativeDisplay::X11Unavailable,
        },
        RawDisplayHandle::Xcb(_) => NativeDisplay::X11Unavailable,
        RawDisplayHandle::Wayland(_) => NativeDisplay::Wayland,
        _ => NativeDisplay::Unknown,
    }
}

fn native_display_from_creation_context(cc: &eframe::CreationContext<'_>) -> NativeDisplay {
    match cc.display_handle() {
        Ok(handle) => native_display_from_raw(&handle.as_raw()),
        Err(_) => NativeDisplay::Unknown,
    }
}

pub fn centered_rect(display: &Display) -> Rect {
    let width = display.width.clamp(640, 1280);
    let height = display.height.clamp(360, 720);
    Rect {
        x: display.x + ((display.width.saturating_sub(width)) / 2) as i32,
        y: display.y + ((display.height.saturating_sub(height)) / 2) as i32,
        width,
        height,
    }
}

pub fn games_for_upcoming_window(
    games: &[schedule::Game],
    now: DateTime<Utc>,
) -> Vec<schedule::Game> {
    let local_today = now.with_timezone(&Local).date_naive();
    let end = local_today + chrono::Duration::days(7);
    games
        .iter()
        .filter(|game| {
            let kickoff_day = game.kickoff_utc.with_timezone(&Local).date_naive();
            kickoff_day >= local_today && kickoff_day <= end
        })
        .cloned()
        .collect()
}

pub fn redzone_control_available(
    games: &[schedule::Game],
    candidates: &[Candidate],
    now: DateTime<Utc>,
) -> bool {
    schedule::redzone_window_active(games, now)
        && source::best_for_channel(candidates, ChannelKind::RedZone).is_some()
}

pub fn appkit_frame(rect: Rect, primary: &Display) -> Rect {
    Rect {
        x: rect.x.saturating_sub(primary.x),
        y: primary
            .y
            .saturating_add(primary.height as i32)
            .saturating_sub(rect.y)
            .saturating_sub(rect.height as i32),
        width: rect.width,
        height: rect.height,
    }
}

fn place_native_window(
    native: &NativeDisplay,
    handle: u64,
    rect: Rect,
    displays: &[Display],
) -> Placement {
    let backend = native.kind();
    if !native.can_place() {
        return layout::manual_placement(
            backend,
            rect,
            manual_placement_reason(backend, "native window movement is unavailable"),
        );
    }
    let result = match native {
        NativeDisplay::Win32 => place_win32_window(handle, rect),
        NativeDisplay::AppKit => place_appkit_window(handle, rect, displays),
        NativeDisplay::Xlib(display) => place_xlib_window(*display, handle, rect),
        NativeDisplay::X11Unavailable | NativeDisplay::Wayland | NativeDisplay::Unknown => {
            Err("native window movement is unavailable".into())
        }
    };
    match result {
        Ok(()) => layout::native_placement(backend, rect, None),
        Err(error) => layout::manual_placement(
            backend,
            rect,
            manual_placement_reason(backend, format!("native placement failed: {error}")),
        ),
    }
}

fn manual_placement_reason(backend: WindowBackendKind, detail: impl AsRef<str>) -> String {
    match backend {
        WindowBackendKind::Wayland => format!(
            "{}; move the player window to the displayed monitor and bounds yourself",
            detail.as_ref()
        ),
        _ => format!(
            "{}; place the player window manually if it did not move",
            detail.as_ref()
        ),
    }
}

#[cfg(target_os = "windows")]
fn place_win32_window(handle: u64, rect: Rect) -> Result<(), String> {
    use std::ffi::c_void;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    unsafe {
        SetWindowPos(
            HWND(handle as *mut c_void),
            None,
            rect.x,
            rect.y,
            rect.width as i32,
            rect.height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|error| error.to_string())
    }
}

#[cfg(not(target_os = "windows"))]
fn place_win32_window(_handle: u64, _rect: Rect) -> Result<(), String> {
    Err("Win32 placement is only available on Windows".into())
}

#[cfg(target_os = "macos")]
fn place_appkit_window(handle: u64, rect: Rect, displays: &[Display]) -> Result<(), String> {
    use objc2::msg_send;
    use objc2_app_kit::NSWindow;
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    let primary = layout::primary_display(displays).ok_or("no primary display")?;
    let frame = appkit_frame(rect, primary);
    let ns_rect = CGRect::new(
        CGPoint::new(frame.x as f64, frame.y as f64),
        CGSize::new(frame.width as f64, frame.height as f64),
    );
    let window = handle as *mut NSWindow;
    unsafe {
        let _: () = msg_send![window, setFrame: ns_rect, display: true];
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn place_appkit_window(_handle: u64, _rect: Rect, _displays: &[Display]) -> Result<(), String> {
    Err("AppKit placement is only available on macOS".into())
}

#[cfg(target_os = "linux")]
fn place_xlib_window(display: NonNull<c_void>, handle: u64, rect: Rect) -> Result<(), String> {
    use std::ffi::{c_int, c_uint, c_ulong};

    use x11_dl::xlib::Xlib;

    let xlib = Xlib::open().map_err(|error| error.to_string())?;
    let display = display.as_ptr() as *mut x11_dl::xlib::Display;
    unsafe {
        if (xlib.XMoveWindow)(display, handle as c_ulong, rect.x as c_int, rect.y as c_int) == 0 {
            return Err("XMoveWindow failed".into());
        }
        if (xlib.XResizeWindow)(
            display,
            handle as c_ulong,
            rect.width as c_uint,
            rect.height as c_uint,
        ) == 0
        {
            return Err("XResizeWindow failed".into());
        }
        (xlib.XFlush)(display);
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn place_xlib_window(_display: NonNull<c_void>, _handle: u64, _rect: Rect) -> Result<(), String> {
    Err("Xlib placement is only available on Linux".into())
}

#[derive(Clone)]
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
    redzone_available: bool,
    warnings: Vec<String>,
    status: String,
    displays: Vec<Display>,
    displays_initialized: bool,
    selected_display: String,
    layout_mode: LayoutMode,
    native_display: NativeDisplay,
    layout_state: LayoutState,
    players: PlayerManager,
    active: BTreeMap<String, ActiveWindow>,
    last_display_check: Instant,
}

impl App {
    fn new(displays: Vec<Display>, native_display: NativeDisplay) -> Result<Self, String> {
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
            redzone_available: false,
            warnings,
            status: "Loading schedule and sources...".into(),
            displays,
            displays_initialized: false,
            selected_display,
            layout_mode: LayoutMode::PopOut,
            native_display,
            layout_state,
            active: BTreeMap::new(),
            last_display_check: Instant::now() - Duration::from_secs(2),
        };
        app.refresh();
        Ok(app)
    }

    fn refresh(&mut self) {
        match self.runtime.block_on(load_data(&self.config)) {
            Ok(loaded) => {
                let visible_games = games_for_upcoming_window(&loaded.games, Utc::now());
                let total_games = loaded.games.len();
                self.games = visible_games;
                self.candidates = loaded.candidates;
                self.redzone_available = loaded.redzone_available;
                self.warnings.extend(loaded.warnings);
                let stale = loaded.snapshot.is_stale();
                self.status = format!(
                    "Loaded {} games in the next 7 days ({} total) and {} candidates{}",
                    self.games.len(),
                    total_games,
                    self.candidates.len(),
                    if stale { " (schedule is stale)" } else { "" }
                );
            }
            Err(error) => {
                self.status = format!("Could not load schedule or sources: {error}");
                self.games.clear();
                self.candidates.clear();
                self.redzone_available = false;
            }
        }
    }

    fn watch_game(&mut self, game_id: &str) {
        let Some(candidate) = source::best_for_game(&self.candidates, game_id) else {
            self.status = format!(
                "No healthy stream is available for {game_id}; other games remain playable"
            );
            return;
        };
        let chosen = candidate.clone();
        self.launch_candidate(chosen, game_id);
    }

    fn watch_redzone(&mut self) {
        if !self.redzone_available {
            self.status = "RedZone is not available outside the Sunday window or without a healthy channel feed".into();
            return;
        }
        let Some(candidate) = source::best_for_channel(&self.candidates, ChannelKind::RedZone)
        else {
            self.status = "No healthy RedZone feed is available".into();
            return;
        };
        let chosen = candidate.clone();
        self.launch_candidate(chosen, "RedZone");
    }

    fn launch_candidate(&mut self, chosen: Candidate, label: &str) {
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
        let requested = self.requested_rect(&display, self.active.len());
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
                let placement = if self.layout_mode == LayoutMode::Grid {
                    None
                } else {
                    Some(self.place_launched(&launched, placed))
                };
                self.status = format!("Watching {} via {} — {}", label, chosen.id, chosen.reason);
                self.active.insert(
                    chosen.id.clone(),
                    ActiveWindow {
                        game_id: chosen.game_id.clone(),
                        reason: chosen.reason.clone(),
                        player: launched.player.clone(),
                        launched,
                    },
                );
                if self.layout_mode == LayoutMode::Grid {
                    self.arrange_grid(&display.id);
                } else if let Some(placement) = placement {
                    self.upsert_layout_record(
                        &chosen.id,
                        &display.id,
                        LayoutMode::PopOut,
                        None,
                        Some(placement.clone()),
                    );
                    let _ = layout::save_state(&self.layout_state);
                    self.push_placement_status(&placement);
                }
            }
            Err(error) => self.status = format!("Could not start playback: {error}"),
        }
    }

    fn requested_rect(&self, display: &Display, active_count: usize) -> Rect {
        if self.layout_mode == LayoutMode::Grid {
            let tiles = layout::grid_bounds(display.bounds(), active_count + 1);
            return tiles
                .get(active_count)
                .copied()
                .unwrap_or_else(|| layout::fit_to_display(centered_rect(display), display));
        }
        layout::fit_to_display(centered_rect(display), display)
    }

    fn place_launched(&self, launched: &LaunchedPlayer, requested: Rect) -> Placement {
        if launched.player != "mpv" {
            return layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    "automatic placement requires mpv IPC",
                ),
            );
        }
        if !self.native_display.can_place() {
            return layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    "native window movement is unavailable",
                ),
            );
        }
        let handle = self.runtime.block_on(mpv_ipc::query_window_id_with_timeout(
            &launched.endpoint,
            Duration::from_millis(700),
        ));
        match handle {
            Ok(handle) => {
                place_native_window(&self.native_display, handle, requested, &self.displays)
            }
            Err(error) => layout::manual_placement(
                self.native_display.kind(),
                requested,
                manual_placement_reason(
                    self.native_display.kind(),
                    format!("could not query the player window: {error}"),
                ),
            ),
        }
    }

    fn arrange_grid(&mut self, display_id: &str) {
        let Some(display) = self
            .displays
            .iter()
            .find(|display| display.id == display_id)
            .cloned()
        else {
            return;
        };
        let stream_ids: Vec<String> = self.active.keys().cloned().collect();
        let tiles = layout::grid_bounds(display.bounds(), stream_ids.len());
        let mut manual = false;
        for (index, stream_id) in stream_ids.iter().enumerate() {
            let Some(launched) = self
                .active
                .get(stream_id)
                .map(|window| window.launched.clone())
            else {
                continue;
            };
            let placement = self.place_launched(&launched, tiles[index]);
            manual |= placement.status == PlacementStatus::Manual;
            self.upsert_layout_record(
                stream_id,
                &display.id,
                LayoutMode::Grid,
                Some(index),
                Some(placement),
            );
        }
        let _ = layout::save_state(&self.layout_state);
        self.status = format!(
            "Arranged {} external player windows on {}{}",
            stream_ids.len(),
            display.name,
            if manual {
                "; some windows require manual placement"
            } else {
                ""
            }
        );
    }

    fn push_placement_status(&mut self, placement: &Placement) {
        if placement.status == PlacementStatus::Manual {
            self.status.push_str("; ");
            self.status.push_str(
                placement
                    .reason
                    .as_deref()
                    .unwrap_or("manual placement may be required"),
            );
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

    fn upsert_layout_record(
        &mut self,
        stream_id: &str,
        display_id: &str,
        mode: LayoutMode,
        tile: Option<usize>,
        placement: Option<Placement>,
    ) {
        if let Some(record) = self
            .layout_state
            .records
            .iter_mut()
            .find(|record| record.stream_id == stream_id)
        {
            record.display_id = display_id.into();
            record.mode = mode;
            record.tile = tile;
            record.placement = placement;
            return;
        }
        self.layout_state.records.push(LayoutRecord {
            stream_id: stream_id.into(),
            mode,
            display_id: display_id.into(),
            tile,
            placement,
        });
    }

    fn assign_display(&mut self, stream_id: &str, display_id: &str) {
        let Some(display) = self
            .displays
            .iter()
            .find(|display| display.id == display_id)
            .cloned()
        else {
            return;
        };
        if self.layout_mode == LayoutMode::Grid {
            self.arrange_grid(&display.id);
            return;
        }
        let Some(launched) = self
            .active
            .get(stream_id)
            .map(|window| window.launched.clone())
        else {
            self.upsert_layout_record(stream_id, &display.id, LayoutMode::PopOut, None, None);
            let _ = layout::save_state(&self.layout_state);
            self.status = format!("Assigned {stream_id} to {display_id}");
            return;
        };
        let requested = layout::fit_to_display(centered_rect(&display), &display);
        let placement = self.place_launched(&launched, requested);
        self.upsert_layout_record(
            stream_id,
            &display.id,
            LayoutMode::PopOut,
            None,
            Some(placement.clone()),
        );
        let _ = layout::save_state(&self.layout_state);
        self.status = format!("Assigned {stream_id} to {}", display.name);
        self.push_placement_status(&placement);
    }

    fn check_display_topology(&mut self, frame: &eframe::Frame) {
        if self.last_display_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_display_check = Instant::now();
        let displays = displays_from_frame(frame);
        if displays.is_empty() || (self.displays_initialized && displays == self.displays) {
            return;
        }
        let topology_changed = self.displays_initialized;
        self.displays_initialized = true;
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
        if topology_changed {
            let _ = layout::save_state(&self.layout_state);
            self.status = "Display topology changed; stored layouts were reconciled".into();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.check_display_topology(frame);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Games");
            ui.label(&self.status);
            if ui.button("Refresh schedule and sources").clicked() {
                self.refresh();
            }
            ui.horizontal(|ui| {
                ui.label("Layout");
                ui.radio_value(&mut self.layout_mode, LayoutMode::PopOut, "Pop-out");
                ui.radio_value(&mut self.layout_mode, LayoutMode::Grid, "External grid");
            });
            ui.label(format!(
                "Window backend: {:?}",
                self.native_display.kind()
            ));
            let target_display_ids: Vec<String> =
                self.displays.iter().map(|display| display.id.clone()).collect();
            egui::ComboBox::from_label("Display for new streams")
                .selected_text(
                    self.displays
                        .iter()
                        .find(|display| display.id == self.selected_display)
                        .map(|display| display.name.as_str())
                        .unwrap_or("unknown"),
                )
                .show_ui(ui, |ui| {
                    for id in &target_display_ids {
                        let name = self
                            .displays
                            .iter()
                            .find(|display| &display.id == id)
                            .map(|display| display.name.as_str())
                            .unwrap_or(id.as_str());
                        if ui.selectable_label(self.selected_display == *id, name).clicked() {
                            self.selected_display = id.clone();
                        }
                    }
                });
            if self.native_display.kind() == WindowBackendKind::Wayland {
                ui.label(
                    "Wayland does not allow reliable window moving; place player windows manually when prompted.",
                );
            }
            let manual_count = self
                .layout_state
                .records
                .iter()
                .filter(|record| {
                    record
                        .placement
                        .as_ref()
                        .is_some_and(|placement| placement.status == PlacementStatus::Manual)
                })
                .count();
            if manual_count > 0 {
                ui.label(format!(
                    "{manual_count} player window(s) require manual placement; intended bounds are saved in the layout state."
                ));
            }
            ui.separator();
            if self.redzone_available && ui.button("Watch NFL RedZone").clicked() {
                self.watch_redzone();
            }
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
                let placement = self
                    .layout_state
                    .records
                    .iter()
                    .find(|record| record.stream_id == stream_id)
                    .and_then(|record| record.placement.clone());
                if let Some(placement) = placement {
                    ui.label(format!(
                        "Placement: {:?} on {:?}{}",
                        placement.status,
                        placement.backend,
                        placement
                            .reason
                            .map(|reason| format!(" — {reason}"))
                            .unwrap_or_default()
                    ));
                }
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
    redzone_available: bool,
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
    let redzone_available = redzone_control_available(&snapshot.games, &matched, Utc::now());
    Ok(LoadedData {
        games: snapshot.games.clone(),
        candidates: matched,
        redzone_available,
        warnings,
        snapshot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_from_headless_frame_are_empty() {
        assert!(displays_from_frame(&eframe::Frame::_new_kittest()).is_empty());
    }
}
