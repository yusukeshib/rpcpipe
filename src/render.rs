//! Generic, schema-agnostic rendering of intercepted frames.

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
    pub fn label(self) -> &'static str {
        match self {
            Dir::ToServer => "\u{25b6} in ",
            Dir::ToClient => "\u{25c0} out",
        }
    }
}

/// Render one frame's payload into a (possibly multi-line) string. Returns an
/// empty string when the frame should be skipped. Never panics.
pub fn render(payload: &[u8], output: Output) -> String {
    let value: Option<serde_json::Value> = match output {
        Output::Raw => None,
        _ => serde_json::from_slice(payload).ok(),
    };

    match (output, value) {
        (Output::Raw, _) | (_, None) => String::from_utf8_lossy(payload).trim_end().to_string(),
        (Output::Compact, Some(v)) => v.to_string(),
        (Output::Pretty, Some(v)) => {
            if std::io::stdout().is_terminal() || std::io::stderr().is_terminal() {
                colored_json::to_colored_json_auto(&v).unwrap_or_else(|_| v.to_string())
            } else {
                serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())
            }
        }
    }
}
