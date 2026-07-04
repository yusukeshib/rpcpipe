//! Side-channel rendering of intercepted frames to stderr.

use std::io::IsTerminal;

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub enum Output {
    /// Colorized, indented JSON (falls back to plain when not a TTY).
    Pretty,
    /// Single-line compact JSON (re-serialized).
    Compact,
    /// Exact original payload bytes, untouched.
    Raw,
}

#[derive(Copy, Clone, Debug)]
pub enum Dir {
    /// client -> child (what you send in)
    ToServer,
    /// child -> client (what comes back)
    ToClient,
}

impl Dir {
    fn label(self) -> &'static str {
        match self {
            Dir::ToServer => "\u{25b6} in ",
            Dir::ToClient => "\u{25c0} out",
        }
    }
}

/// Render one frame's payload to stderr. Never panics; on parse failure it
/// echoes the raw bytes so nothing is silently dropped.
pub fn render(payload: &[u8], dir: Dir, output: Output) {
    let label = dir.label();

    let value: Option<serde_json::Value> = match output {
        Output::Raw => None,
        _ => serde_json::from_slice(payload).ok(),
    };

    match (output, value) {
        (Output::Raw, _) | (_, None) => {
            eprintln!("{label} {}", String::from_utf8_lossy(payload).trim_end());
        }
        (Output::Compact, Some(v)) => {
            eprintln!("{label} {v}");
        }
        (Output::Pretty, Some(v)) => {
            let body = if std::io::stderr().is_terminal() {
                colored_json::to_colored_json_auto(&v)
                    .unwrap_or_else(|_| v.to_string())
            } else {
                serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())
            };
            // Prefix only the first line; indent continuation lines to align.
            let mut lines = body.lines();
            if let Some(first) = lines.next() {
                eprintln!("{label} {first}");
                for line in lines {
                    eprintln!("       {line}");
                }
            }
        }
    }
}
