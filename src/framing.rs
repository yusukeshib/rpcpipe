//! Frame reading for stdio RPC streams.
//!
//! Two framings are supported:
//! - `Jsonl`: newline-delimited JSON (MCP stdio, pi `--mode rpc`, NDJSON).
//!   Splits on LF only; a trailing CR is stripped from the payload.
//! - `ContentLength`: `Content-Length:` header framing (LSP, DAP, BSP).

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub enum Framing {
    /// Newline-delimited JSON (LF only). MCP stdio, pi --mode rpc, NDJSON.
    Jsonl,
    /// `Content-Length:` header framing. LSP / DAP / BSP.
    ContentLength,
}

/// Reads complete frames while preserving the exact bytes for verbatim
/// forwarding. `next_frame` returns `(raw, payload)`:
/// - `raw`: every byte consumed (delimiter/headers included) — forward this untouched.
/// - `payload`: just the JSON bytes — parse/render this.
pub struct FrameReader<R> {
    inner: BufReader<R>,
    framing: Framing,
}

impl<R: AsyncRead + Unpin> FrameReader<R> {
    pub fn new(reader: R, framing: Framing) -> Self {
        Self {
            inner: BufReader::new(reader),
            framing,
        }
    }

    pub async fn next_frame(&mut self) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
        match self.framing {
            Framing::Jsonl => self.next_jsonl().await,
            Framing::ContentLength => self.next_content_length().await,
        }
    }

    async fn next_jsonl(&mut self) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
        let mut raw = Vec::new();
        let n = self.inner.read_until(b'\n', &mut raw).await?;
        if n == 0 {
            return Ok(None);
        }
        let mut payload = raw.clone();
        if payload.last() == Some(&b'\n') {
            payload.pop();
            if payload.last() == Some(&b'\r') {
                payload.pop();
            }
        }
        Ok(Some((raw, payload)))
    }

    async fn next_content_length(&mut self) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
        let mut raw = Vec::new();
        let mut content_length: Option<usize> = None;

        loop {
            let mut line = Vec::new();
            let n = self.inner.read_until(b'\n', &mut line).await?;
            if n == 0 {
                if raw.is_empty() {
                    return Ok(None);
                }
                break;
            }
            raw.extend_from_slice(&line);

            // Strip CRLF for header parsing.
            let mut trimmed = line;
            if trimmed.last() == Some(&b'\n') {
                trimmed.pop();
                if trimmed.last() == Some(&b'\r') {
                    trimmed.pop();
                }
            }
            if trimmed.is_empty() {
                break; // blank line ends headers
            }
            if let Ok(s) = std::str::from_utf8(&trimmed) {
                if let Some((name, value)) = s.split_once(':') {
                    if name.trim().eq_ignore_ascii_case("content-length") {
                        content_length = value.trim().parse().ok();
                    }
                }
            }
        }

        let len = content_length.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "missing or invalid Content-Length header",
            )
        })?;

        let mut body = vec![0u8; len];
        self.inner.read_exact(&mut body).await?;
        raw.extend_from_slice(&body);
        Ok(Some((raw, body)))
    }
}
