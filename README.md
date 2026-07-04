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

## Modes

### Proxy — `rpcpipe [OPTIONS] -- <command> [args...]`

Spawns the child and sits in the middle. Bytes on stdin/stdout are forwarded to
and from the child untouched; a human-readable copy goes to **stderr**, labelled
by direction (`▶ in ` client→child, `◀ out` child→client).

```sh
rpcpipe -- pi --mode rpc
rpcpipe --framing content-length -- rust-analyzer
```

### Filter — `... | rpcpipe [OPTIONS]`

No child; reads a framed JSON stream on **stdin** and writes to **stdout**, like
`jq`. rpcpipe stays schema-agnostic — any app-specific formatting is a jq
program passed via `--jq`. Each output value prints one per line: strings raw
(like `jq -r`), everything else as compact JSON.

```sh
# generic pretty-print
some-json-rpc-server | rpcpipe --output compact

# turn pi's event stream into a readable transcript (pi knowledge lives in the
# jq program, not in rpcpipe)
pi --mode json @prompt.md | rpcpipe --jq '
  if .type=="message_end" and .message.role=="assistant" then
    (.message.content[] | if .type=="text" then .text
                          elif .type=="thinking" then "\u001b[2m\(.thinking)\u001b[0m"
                          else empty end)
  elif .type=="tool_execution_start" then "\u001b[33m▸ \(.toolName)\u001b[0m \(.args|tojson)"
  elif .type=="tool_execution_end"   then "  \((.result.content//[]|map(.text//"")|join(""))|gsub("\\s+";" "))"
  elif .type=="agent_end" then "\u001b[32m── done ──\u001b[0m"
  else empty end'
```

### Options

| Flag | Values | Default | Meaning |
| --- | --- | --- | --- |
| `--framing` | `jsonl`, `content-length` | `jsonl` | Wire framing. `jsonl` = newline-delimited (MCP stdio, pi, NDJSON); `content-length` = header framing (LSP/DAP/BSP). |
| `--jq` | jq program | — | Filter mode only. Transform each frame through a jq program (via the `jaq` engine). |
| `--output` | `pretty`, `compact`, `raw` | `pretty` | Generic renderer used when `--jq` is absent. |
| `-q`, `--quiet` | | off | Proxy mode only: pure passthrough, render nothing. |

Pretty output is colorized when a TTY is attached and plain otherwise. In proxy
mode, bytes on stdin/stdout are always forwarded untouched.

## Build

```sh
cargo build --release
```
