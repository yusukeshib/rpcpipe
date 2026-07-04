//! Optional jq transform (via the `jaq` engine).
//!
//! rpcpipe stays schema-agnostic: any per-message formatting (including
//! app-specific transcripts) is expressed as a jq program passed on the command
//! line, not baked into the tool. Each frame's JSON is fed through the program;
//! each output value is printed one per line — strings raw (like `jq -r`),
//! everything else as compact JSON.

use anyhow::{anyhow, Result};
use jaq_core::load::{Arena, File, Loader};
use jaq_core::{data, unwrap_valr, Compiler, Ctx, Vars};
use jaq_json::{read, Val};
use jaq_std::ValT; // brings `as_bytes` into scope

/// A compiled jq program, reusable across frames.
pub struct Program {
    filter: jaq_core::Filter<data::JustLut<Val>>,
}

impl Program {
    /// Compile a jq program string.
    pub fn compile(code: &str) -> Result<Self> {
        let defs = jaq_core::defs().chain(jaq_std::defs()).chain(jaq_json::defs());
        let funs = jaq_core::funs().chain(jaq_std::funs()).chain(jaq_json::funs());

        let loader = Loader::new(defs);
        let arena = Arena::default();
        let modules = loader
            .load(&arena, File { code, path: () })
            .map_err(|_| anyhow!("jq: failed to parse program"))?;
        let filter = Compiler::default()
            .with_funs(funs)
            .compile(modules)
            .map_err(|_| anyhow!("jq: failed to compile program"))?;
        Ok(Self { filter })
    }

    /// Run the program over one JSON payload, returning the rendered output
    /// lines (each already newline-free). Parse/eval errors are surfaced as a
    /// single dimmed diagnostic line rather than aborting the stream.
    pub fn run(&self, payload: &[u8]) -> Vec<String> {
        let bytes: &[u8] = payload;
        let input = match read::parse_single(&bytes) {
            Ok(v) => v,
            Err(_) => {
                let raw = String::from_utf8_lossy(payload);
                let raw = raw.trim_end();
                return if raw.is_empty() {
                    Vec::new()
                } else {
                    vec![format!("\x1b[2m{raw}\x1b[0m")]
                };
            }
        };

        let ctx = Ctx::<data::JustLut<Val>>::new(&self.filter.lut, Vars::new([]));
        let mut lines = Vec::new();
        for result in self.filter.id.run((ctx, input)).map(unwrap_valr) {
            match result {
                Ok(v) => match v.as_bytes() {
                    Some(b) => lines.push(String::from_utf8_lossy(b).into_owned()),
                    None => lines.push(v.to_string()),
                },
                Err(e) => lines.push(format!("\x1b[31mjq error: {e}\x1b[0m")),
            }
        }
        lines
    }
}
