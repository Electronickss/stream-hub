use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::{Instant, sleep, timeout};

#[cfg(unix)]
use tokio::net::UnixStream;
#[cfg(windows)]
use tokio::net::windows::named_pipe::ClientOptions;

const REQUEST_ID: u64 = 1;

#[derive(Debug, Error)]
pub enum MpvIpcError {
    #[error("mpv IPC timed out")]
    Timeout,
    #[error("mpv IPC request failed: {0}")]
    Request(String),
    #[error("mpv IPC returned no window handle")]
    NoWindow,
    #[error("mpv IPC response was invalid: {0}")]
    InvalidResponse(#[from] serde_json::Error),
    #[error("mpv IPC I/O failed: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Deserialize)]
struct MpvResponse {
    request_id: Option<u64>,
    error: Option<String>,
    data: Option<serde_json::Value>,
}

enum IpcStream {
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(windows)]
    NamedPipe(tokio::net::windows::named_pipe::Client),
}

impl AsyncRead for IpcStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            IpcStream::Unix(stream) => Pin::new(stream).poll_read(cx, buf),
            #[cfg(windows)]
            IpcStream::NamedPipe(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for IpcStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            #[cfg(unix)]
            IpcStream::Unix(stream) => Pin::new(stream).poll_write(cx, buf),
            #[cfg(windows)]
            IpcStream::NamedPipe(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            IpcStream::Unix(stream) => Pin::new(stream).poll_flush(cx),
            #[cfg(windows)]
            IpcStream::NamedPipe(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            IpcStream::Unix(stream) => Pin::new(stream).poll_shutdown(cx),
            #[cfg(windows)]
            IpcStream::NamedPipe(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

pub fn parse_window_id_response(line: &str, request_id: u64) -> Result<Option<u64>, MpvIpcError> {
    let Ok(response) = serde_json::from_str::<MpvResponse>(line) else {
        return Ok(None);
    };
    if response.request_id != Some(request_id) {
        return Ok(None);
    }
    if response.error.as_deref() != Some("success") {
        return Err(MpvIpcError::Request(
            response.error.unwrap_or_else(|| "missing error".into()),
        ));
    }
    let data = response.data.ok_or(MpvIpcError::NoWindow)?;
    let handle = match data {
        serde_json::Value::Number(number) => number.as_u64(),
        serde_json::Value::String(value) => value.parse::<u64>().ok(),
        _ => None,
    };
    handle.map(Some).ok_or(MpvIpcError::NoWindow)
}

pub async fn query_window_id_with_timeout(
    endpoint: &str,
    budget: Duration,
) -> Result<u64, MpvIpcError> {
    let deadline = Instant::now() + budget;
    let mut stream = connect_with_retry(endpoint, deadline).await?;
    let request =
        format!("{{\"command\":[\"get_property\",\"window-id\"],\"request_id\":{REQUEST_ID}}}\n");
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;

    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(MpvIpcError::Timeout)?;
        let read = timeout(remaining, stream.read(&mut chunk))
            .await
            .map_err(|_| MpvIpcError::Timeout)??;
        if read == 0 {
            return Err(MpvIpcError::NoWindow);
        }
        buffer.extend_from_slice(&chunk[..read]);
        while let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = buffer.drain(..=index).collect();
            let line = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
            if let Some(handle) = parse_window_id_response(&line, REQUEST_ID)? {
                return Ok(handle);
            }
        }
    }
}

async fn connect_with_retry(endpoint: &str, deadline: Instant) -> Result<IpcStream, MpvIpcError> {
    loop {
        if let Ok(stream) = connect(endpoint).await {
            return Ok(stream);
        }
        if Instant::now() >= deadline {
            return Err(MpvIpcError::Timeout);
        }
        sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(unix)]
async fn connect(endpoint: &str) -> io::Result<IpcStream> {
    UnixStream::connect(endpoint).await.map(IpcStream::Unix)
}

#[cfg(windows)]
async fn connect(endpoint: &str) -> io::Result<IpcStream> {
    ClientOptions::new()
        .open(endpoint)
        .map(IpcStream::NamedPipe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpv_window_id_parses_ipc_response() {
        assert_eq!(
            parse_window_id_response(
                r#"{"data":12345,"error":"success","request_id":1}"#,
                REQUEST_ID
            )
            .unwrap(),
            Some(12345)
        );
        assert_eq!(
            parse_window_id_response(
                r#"{"data":"67890","error":"success","request_id":1}"#,
                REQUEST_ID
            )
            .unwrap(),
            Some(67890)
        );
        assert_eq!(
            parse_window_id_response(r#"{"event":"property-change"}"#, REQUEST_ID).unwrap(),
            None
        );
        assert!(
            parse_window_id_response(
                r#"{"data":null,"error":"property unavailable","request_id":1}"#,
                REQUEST_ID
            )
            .is_err()
        );
    }
}
