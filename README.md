# rpcpipe

A transparent pretty-printer / proxy for stdio JSON-RPC and JSONL streams.

`rpcpipe` spawns a child process and sits in the middle: your real client talks
to `rpcpipe` over stdin/stdout, and `rpcpipe` forwards every byte to/from the
child **verbatim** (so the wire protocol is never corrupted) while rendering a
human-readable copy of the traffic to **stderr**.

```
your client  <--stdin/stdout (verbatim)-->  rpcpipe  <--spawn-->  child (e.g. pi --mode rpc)
                                               |
                                               +--> stderr: pretty, direction-labelled view
```

## Usage

```sh
rpcpipe [OPTIONS] -- <command> [args...]

rpcpipe -- pi --mode rpc
rpcpipe --framing content-length -- rust-analyzer
rpcpipe --output compact -- some-mcp-server
```

### Options

| Flag | Values | Default | Meaning |
| --- | --- | --- | --- |
| `--framing` | `jsonl`, `content-length` | `jsonl` | Wire framing. `jsonl` = newline-delimited (MCP stdio, pi, NDJSON); `content-length` = header framing (LSP/DAP/BSP). |
| `--output` | `pretty`, `compact`, `raw` | `pretty` | How intercepted frames are rendered on stderr. |
| `-q`, `--quiet` | | off | Pure passthrough; render nothing. |

Rendered frames are labelled by direction: `▶ in ` (client → child) and
`◀ out` (child → client). Pretty output is colorized when stderr is a TTY and
plain otherwise. Bytes on stdout/stdin are always forwarded untouched.

## Build

```sh
cargo build --release
```
