use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use process_wrap::std::ChildWrapper;
use process_wrap::std::CommandWrap;
#[cfg(windows)]
use process_wrap::std::JobObject;
#[cfg(unix)]
use process_wrap::std::ProcessGroup;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use thiserror::Error;

#[cfg(not(windows))]
use crate::config::data_dir;
use crate::config::{PlayerCommand, PlayerConfig};
use crate::source::is_allowed_url;

static LAUNCH_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum PlaybackError {
    #[error("player {player:?} is not configured")]
    PlayerNotConfigured { player: String },
    #[error("player {player:?} was not found on PATH")]
    PlayerNotFound { player: String },
    #[error("no supported player is available")]
    NoPlayer,
    #[error("URL scheme is not allowed for playback")]
    UrlNotAllowed,
    #[error("player {player:?} failed to launch stream {stream}: {source}")]
    Launch {
        player: String,
        stream: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to stop stream {stream}: {source}")]
    Stop {
        stream: String,
        #[source]
        source: std::io::Error,
    },
    #[error("player header file at {path:?} could not be written: {source}")]
    HeaderFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub stream_id: String,
    pub url: String,
    pub player: Option<String>,
    pub screen: Option<i32>,
    pub geometry: Option<String>,
    pub headers: Vec<String>,
    pub cookie_header: Option<String>,
}

impl LaunchRequest {
    pub fn new(stream_id: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            stream_id: stream_id.into(),
            url: url.into(),
            player: None,
            screen: None,
            geometry: None,
            headers: Vec::new(),
            cookie_header: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchedPlayer {
    pub stream_id: String,
    pub player: String,
    pub endpoint: String,
    pub argv: Vec<OsString>,
}

struct PlayerProcess {
    endpoint: String,
    child: Box<dyn ChildWrapper>,
    header_file: Option<PathBuf>,
    player_id: String,
    reaped: bool,
}

#[derive(Default)]
pub struct PlayerManager {
    players: Mutex<HashMap<String, PlayerProcess>>,
    config: PlayerConfig,
}

impl PlayerManager {
    pub fn new(config: PlayerConfig) -> Self {
        Self {
            players: Mutex::new(HashMap::new()),
            config,
        }
    }

    pub fn detect(
        &self,
        requested: Option<&str>,
    ) -> Result<(String, PlayerCommand), PlaybackError> {
        if let Some(player) = requested {
            let command = self.config.commands.get(player).ok_or_else(|| {
                PlaybackError::PlayerNotConfigured {
                    player: player.into(),
                }
            })?;
            if resolve_executable(&command.program, &env::var("PATH").unwrap_or_default()).is_none()
            {
                return Err(PlaybackError::PlayerNotFound {
                    player: player.into(),
                });
            }
            return Ok((player.into(), command.clone()));
        }
        if let Some(preferred) = &self.config.preferred {
            return self.detect(Some(preferred));
        }
        for player in ["mpv", "vlc", "browser"] {
            let Some(command) = self.config.commands.get(player) else {
                continue;
            };
            if resolve_executable(&command.program, &env::var("PATH").unwrap_or_default()).is_some()
            {
                return Ok((player.into(), command.clone()));
            }
        }
        Err(PlaybackError::NoPlayer)
    }

    pub fn launch(&self, request: LaunchRequest) -> Result<LaunchedPlayer, PlaybackError> {
        if !is_allowed_url(&request.url) {
            return Err(PlaybackError::UrlNotAllowed);
        }
        let (player_id, command) = self.detect(request.player.as_deref())?;
        #[cfg(not(windows))]
        let _ = fs::create_dir_all(data_dir().join("ipc"));
        let endpoint = endpoint_for(&request.stream_id);
        remove_stale_endpoint(&endpoint);
        let mut native = build_command_with_placement(
            &player_id,
            &command,
            &request.url,
            &endpoint,
            request.screen,
            request.geometry.as_deref(),
        );
        let mut header_file = None;
        if player_id == "mpv" {
            let public_headers: Vec<String> = request
                .headers
                .iter()
                .filter(|header| !header.to_ascii_lowercase().starts_with("cookie:"))
                .cloned()
                .collect();
            if !public_headers.is_empty() {
                native.arg(format!("--http-header-fields={}", public_headers.join(",")));
            }
            if let Some(cookie) = &request.cookie_header {
                let path = write_header_file(&request.stream_id, cookie)?;
                native.arg(format!("--include={}", path.display()));
                header_file = Some(path);
            }
        }
        let argv = native.get_args().map(OsString::from).collect::<Vec<_>>();
        let mut wrapped = CommandWrap::from(native);
        #[cfg(unix)]
        wrapped.wrap(ProcessGroup::leader());
        #[cfg(windows)]
        wrapped.wrap(JobObject);
        let child = wrapped.spawn().map_err(|source| PlaybackError::Launch {
            player: player_id.clone(),
            stream: request.stream_id.clone(),
            source,
        })?;
        self.players.lock().unwrap().insert(
            request.stream_id.clone(),
            PlayerProcess {
                endpoint: endpoint.clone(),
                child,
                header_file,
                player_id: player_id.clone(),
                reaped: false,
            },
        );
        Ok(LaunchedPlayer {
            stream_id: request.stream_id,
            player: player_id,
            endpoint,
            argv,
        })
    }

    pub fn stop(&self, stream_id: &str) -> Result<(), PlaybackError> {
        let mut process = self
            .players
            .lock()
            .unwrap()
            .remove(stream_id)
            .ok_or_else(|| PlaybackError::Stop {
                stream: stream_id.into(),
                source: std::io::Error::new(std::io::ErrorKind::NotFound, "stream is not running"),
            })?;
        let kill_result = if process.reaped {
            Ok(())
        } else {
            process.child.kill()
        };
        let wait_result = if process.reaped {
            Ok(())
        } else {
            process.child.wait().map(|_| ())
        };
        remove_stale_endpoint(&process.endpoint);
        if let Some(path) = &process.header_file {
            let _ = fs::remove_file(path);
        }
        kill_result
            .and(wait_result)
            .map_err(|source| PlaybackError::Stop {
                stream: stream_id.into(),
                source,
            })
    }

    pub fn running(&self) -> Vec<String> {
        self.players.lock().unwrap().keys().cloned().collect()
    }

    pub fn finished(&self) -> Vec<String> {
        let mut players = self.players.lock().unwrap();
        let mut finished = Vec::new();
        let ids: Vec<String> = players.keys().cloned().collect();
        for id in ids {
            let Some(process) = players.get_mut(&id) else {
                continue;
            };
            match process.child.try_wait() {
                Ok(Some(_)) => {
                    process.reaped = true;
                    if process.player_id != "browser" {
                        finished.push(id);
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    if process.player_id != "browser" {
                        finished.push(id);
                    }
                }
            }
        }
        for id in &finished {
            if let Some(process) = players.remove(id) {
                remove_stale_endpoint(&process.endpoint);
                if let Some(path) = &process.header_file {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        finished
    }

    pub fn stop_all(&self) {
        let ids = self.running();
        for id in ids {
            let _ = self.stop(&id);
        }
    }
}

impl Drop for PlayerManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

pub fn resolve_executable(program: &str, path: &str) -> Option<PathBuf> {
    if program.contains(std::path::MAIN_SEPARATOR) {
        let candidate = PathBuf::from(program);
        return candidate.is_file().then_some(candidate);
    }
    for dir in env::split_paths(path) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for extension in ["exe", "bat", "cmd"] {
                let candidate = dir.join(format!("{program}.{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn build_command(
    player_id: &str,
    command: &PlayerCommand,
    url: &str,
    endpoint: &str,
) -> Command {
    let mut native = Command::new(&command.program);
    let mut substituted = false;
    for arg in &command.args {
        if arg == "{url}" {
            native.arg(url);
            substituted = true;
        } else {
            native.arg(arg);
        }
    }
    if !substituted {
        native.arg(url);
    }
    if player_id == "mpv" {
        native.arg(format!("--input-ipc-server={endpoint}"));
    }
    native
}

pub fn build_command_with_placement(
    player_id: &str,
    command: &PlayerCommand,
    url: &str,
    endpoint: &str,
    screen: Option<i32>,
    geometry: Option<&str>,
) -> Command {
    let mut native = build_command(player_id, command, url, endpoint);
    if player_id == "mpv" {
        if let Some(screen) = screen {
            native.arg(format!("--screen={screen}"));
        }
        if let Some(geometry) = geometry {
            native.arg(format!("--geometry={geometry}"));
        }
    }
    native
}

pub fn geometry_string(rect: &crate::layout::Rect) -> String {
    format!("{}x{}+{}+{}", rect.width, rect.height, rect.x, rect.y)
}

fn header_file_path(stream_id: &str) -> PathBuf {
    let safe: String = stream_id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    crate::config::data_dir()
        .join("headers")
        .join(format!("{safe}.conf"))
}

fn write_header_file(stream_id: &str, cookie: &str) -> Result<PathBuf, PlaybackError> {
    let path = header_file_path(stream_id);
    let parent = path.parent().ok_or_else(|| PlaybackError::HeaderFile {
        path: path.clone(),
        source: std::io::Error::other("header file has no parent directory"),
    })?;
    fs::create_dir_all(parent).map_err(|source| PlaybackError::HeaderFile {
        path: path.clone(),
        source,
    })?;
    fs::write(&path, format!("http-header-fields=Cookie: {cookie}\n")).map_err(|source| {
        PlaybackError::HeaderFile {
            path: path.clone(),
            source,
        }
    })?;
    #[cfg(unix)]
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|source| {
        PlaybackError::HeaderFile {
            path: path.clone(),
            source,
        }
    })?;
    Ok(path)
}

fn endpoint_for(stream_id: &str) -> String {
    let counter = LAUNCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let safe: String = stream_id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\stream-hub-{safe}-{counter}")
    }
    #[cfg(not(windows))]
    {
        data_dir()
            .join("ipc")
            .join(format!("{safe}-{counter}.sock"))
            .to_string_lossy()
            .into_owned()
    }
}

fn remove_stale_endpoint(endpoint: &str) {
    let path = Path::new(endpoint);
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::process::ExitStatus;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Debug)]
    struct FailingTryWaitChild {
        killed: Arc<AtomicBool>,
        waited: Arc<AtomicBool>,
    }

    impl ChildWrapper for FailingTryWaitChild {
        fn inner(&self) -> &dyn ChildWrapper {
            self
        }

        fn inner_mut(&mut self) -> &mut dyn ChildWrapper {
            self
        }

        fn into_inner(self: Box<Self>) -> Box<dyn ChildWrapper> {
            self
        }

        fn id(&self) -> u32 {
            0
        }

        fn try_clone(&self) -> Option<Box<dyn ChildWrapper>> {
            None
        }

        fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            Err(io::Error::other("try_wait failed"))
        }

        fn kill(&mut self) -> io::Result<()> {
            self.killed.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn wait(&mut self) -> io::Result<ExitStatus> {
            self.waited.store(true, Ordering::SeqCst);
            Err(io::Error::other("wait should be skipped"))
        }
    }

    #[test]
    fn browser_try_wait_error_keeps_stream_killable() {
        let killed = Arc::new(AtomicBool::new(false));
        let waited = Arc::new(AtomicBool::new(false));
        let child = FailingTryWaitChild {
            killed: Arc::clone(&killed),
            waited: Arc::clone(&waited),
        };
        let manager = PlayerManager::default();
        manager.players.lock().unwrap().insert(
            "game-one".into(),
            PlayerProcess {
                endpoint: "stream-hub-test-try-wait-error.sock".into(),
                child: Box::new(child),
                header_file: None,
                player_id: "browser".into(),
                reaped: false,
            },
        );

        assert!(manager.finished().is_empty());
        assert_eq!(manager.running(), vec!["game-one".to_string()]);
        let stop = manager.stop("game-one");
        assert!(stop.is_err(), "wait error should surface");
        assert!(killed.load(Ordering::SeqCst));
        assert!(waited.load(Ordering::SeqCst));
        assert!(manager.running().is_empty());
    }
}
