//! rpcpipe — a transparent pretty-printer / proxy for stdio JSON-RPC and JSONL.
//!
//! It spawns a child process and sits in the middle: your real client talks to
//! rpcpipe over stdin/stdout, and rpcpipe forwards every byte to/from the child
//! *verbatim* (so the protocol is never corrupted) while rendering a
//! human-readable copy of the traffic to stderr.
//!
//!     rpcpipe [OPTIONS] -- <command> [args...]
//!     rpcpipe -- pi --mode rpc
//!     rpcpipe --framing content-length -- rust-analyzer

mod framing;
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

    /// How to render intercepted frames on stderr.
    #[arg(long, value_enum, default_value_t = Output::Pretty)]
    output: Output,

    /// Pure passthrough: forward bytes but render nothing.
    #[arg(short, long)]
    quiet: bool,

    /// The command to run, e.g. `-- pi --mode rpc`.
    #[arg(last = true, required = true)]
    command: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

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

    // client -> child
    let up = tokio::spawn(pump(
        tokio::io::stdin(),
        child_stdin,
        cli.framing,
        Dir::ToServer,
        cli.output,
        cli.quiet,
    ));
    // child -> client
    let down = tokio::spawn(pump(
        child_stdout,
        tokio::io::stdout(),
        cli.framing,
        Dir::ToClient,
        cli.output,
        cli.quiet,
    ));

    let status = child.wait().await.context("waiting for child")?;

    // The downstream pump ends at child EOF; the upstream one may still be
    // parked on our stdin. Abort both and exit with the child's code.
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
            render(&payload, dir, output);
        }
    }
    dst.shutdown().await.ok();
    Ok(())
}
