//! rpcpipe — a transparent pretty-printer / proxy for stdio JSON-RPC and JSONL.
//!
//! Two modes, chosen by whether a `-- <command>` is given:
//!
//! * **Proxy** (`rpcpipe [OPTIONS] -- <command> [args...]`): spawns the child
//!   and sits in the middle. Your real client talks to rpcpipe over
//!   stdin/stdout; rpcpipe forwards every byte to/from the child *verbatim*
//!   (protocol never corrupted) while rendering a human-readable copy of the
//!   traffic to **stderr**.
//!
//!     rpcpipe -- pi --mode rpc
//!     rpcpipe --framing content-length -- rust-analyzer
//!
//! * **Filter** (`... | rpcpipe [OPTIONS]`): no child. Reads a framed JSON
//!   stream on **stdin** and writes to **stdout**, like `jq`. Any
//!   app-specific formatting is expressed as a jq program via `--jq` — rpcpipe
//!   itself stays schema-agnostic:
//!
//!     pi --mode json @prompt.md | rpcpipe --jq '<program>'

mod framing;
mod jq;
mod render;

use std::process::Stdio;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::process::Command;

use framing::{FrameReader, Framing};
use render::{render, Dir, Output};

#[derive(Parser, Debug)]
#[command(
    name = "rpcpipe",
    version,
    about = "Transparent pretty-printer / proxy for stdio JSON-RPC and JSONL streams",
    long_about = None
)]
struct Cli {
    /// Wire framing of the stream.
    #[arg(long, value_enum, default_value_t = Framing::Jsonl)]
    framing: Framing,

    /// Transform each frame through a jq program (output: strings raw, else
    /// compact JSON). Schema-specific formatting lives here, not in rpcpipe.
    /// Filter mode only.
    #[arg(long)]
    jq: Option<String>,

    /// Like `--jq`, but read the program from a file (keeps long programs out
    /// of quoting-sensitive config strings). Ignored if `--jq` is also given.
    #[arg(long, value_name = "PATH")]
    jq_file: Option<std::path::PathBuf>,

    /// Style for the generic renderer (when `--jq` is not given).
    #[arg(long, value_enum, default_value_t = Output::Pretty)]
    output: Output,

    /// Proxy mode only: forward bytes but render nothing.
    #[arg(short, long)]
    quiet: bool,

    /// Command to proxy, e.g. `-- pi --mode rpc`. Omit to run as a
    /// stdin -> stdout filter.
    #[arg(last = true)]
    command: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.command.is_empty() {
        run_filter(cli).await
    } else {
        if cli.jq.is_some() || cli.jq_file.is_some() {
            anyhow::bail!("--jq/--jq-file is only supported in filter mode (drop the `-- <command>`)");
        }
        run_proxy(cli).await
    }
}

/// Filter mode: stdin (framed JSON) -> stdout (rendered / jq-transformed).
async fn run_filter(cli: Cli) -> Result<()> {
    let jq_src = match (&cli.jq, &cli.jq_file) {
        (Some(code), _) => Some(code.clone()),
        (None, Some(path)) => Some(
            std::fs::read_to_string(path)
                .with_context(|| format!("reading --jq-file {}", path.display()))?,
        ),
        (None, None) => None,
    };
    let program = match &jq_src {
        Some(code) => Some(jq::Program::compile(code)?),
        None => None,
    };

    let mut reader = FrameReader::new(tokio::io::stdin(), cli.framing);
    let mut out = tokio::io::stdout();
    while let Some((_, payload)) = reader.next_frame().await? {
        match &program {
            Some(prog) => {
                for line in prog.run(&payload) {
                    out.write_all(line.as_bytes()).await?;
                    out.write_all(b"\n").await?;
                }
            }
            None => {
                let body = render(&payload, cli.output);
                if !body.is_empty() {
                    out.write_all(body.as_bytes()).await?;
                    out.write_all(b"\n").await?;
                }
            }
        }
        out.flush().await?;
    }
    Ok(())
}

/// Proxy mode: spawn the child and pump both directions verbatim, rendering a
/// copy to stderr.
async fn run_proxy(cli: Cli) -> Result<()> {
    let (program, args) = cli
        .command
        .split_first()
        .context("no command given (use `-- <command> [args...]`)")?;

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit()) // child diagnostics pass straight through
        .spawn()
        .with_context(|| format!("failed to spawn `{program}`"))?;

    let child_stdin = child.stdin.take().expect("piped stdin");
    let child_stdout = child.stdout.take().expect("piped stdout");

    let up = tokio::spawn(pump(
        tokio::io::stdin(),
        child_stdin,
        cli.framing,
        Dir::ToServer,
        cli.output,
        cli.quiet,
    ));
    let down = tokio::spawn(pump(
        child_stdout,
        tokio::io::stdout(),
        cli.framing,
        Dir::ToClient,
        cli.output,
        cli.quiet,
    ));

    let status = child.wait().await.context("waiting for child")?;
    up.abort();
    down.abort();
    std::process::exit(status.code().unwrap_or(0));
}

async fn pump<R, W>(
    src: R,
    mut dst: W,
    framing: Framing,
    dir: Dir,
    output: Output,
    quiet: bool,
) -> Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut reader = FrameReader::new(src, framing);
    while let Some((raw, payload)) = reader.next_frame().await? {
        // Forward verbatim first so latency/ordering is unaffected by rendering.
        dst.write_all(&raw).await?;
        dst.flush().await?;
        if !quiet {
            let body = render(&payload, output);
            if !body.is_empty() {
                eprintln!("{}", label_lines(dir, &body));
            }
        }
    }
    dst.shutdown().await.ok();
    Ok(())
}

/// Prefix the first line with the direction label; indent continuation lines.
fn label_lines(dir: Dir, body: &str) -> String {
    let label = dir.label();
    let mut lines = body.lines();
    let mut out = match lines.next() {
        Some(first) => format!("{label} {first}"),
        None => return String::new(),
    };
    for line in lines {
        out.push_str("\n       ");
        out.push_str(line);
    }
    out
}
