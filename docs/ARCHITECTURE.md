# Architecture

## Shape

```
apps/desktop            Tauri 2 shell — window, tray, menu, IPC
apps/desktop/src        Svelte 5 + TypeScript, compiled to static assets
crates/hoppr-core       everything that does work
crates/hoppr-cli        the same core, no window
```

`hoppr-core` has no UI dependency and no knowledge of Tauri. The desktop app is a thin layer that calls it and draws the result. The CLI is a second thin layer over the same functions, which is why `hoppr doctor` in a terminal and the Doctor button in the window cannot disagree.

## Data flow

The whole path, in one line:

```
OpenCode  (CLI + Desktop)
   │  HTTPS_PROXY=http://127.0.0.1:41987
   ▼
127.0.0.1:41987   hoppr proxy    CONNECT, allowlist, no TLS termination
   │
   ▼
127.0.0.1:40000   WARP socks5    MASQUE to the edge
   │
   ▼
internet          fresh IPv6 /64, rotated per hop
```

Three loops run around that path. None of them is on it.

```
status loop    10 s    warp-cli status → Snapshot → 1 s broadcast to the UI
egress probe   60 s    cdn-cgi/trace + ipify through WARP → current /64
watch loop    500 ms   tail opencode.log → free-limit line → ses_… id
```

The watch loop is the only one that can start a hop, and a hop is a chain:

```
free-limit line
   └─► agent::hop()    rotate keys, reset endpoint, reconnect, verify /64, bump epoch
         └─► resume()  DELETE the limit rows, `opencode run --session <id> continue`
```

A hop never blocks the proxy: the accept loop keeps serving, and live tunnels
are closed by the epoch bump once the new address is proven.

```
                    ┌──────────── hoppr-core ────────────┐
OpenCode            │                                    │
  HTTPS_PROXY ─────►│ proxy.rs  ── CONNECT ──► socks5.rs │──► WARP 127.0.0.1:40000
  (41987)           │      │                             │        │
                    │      └── watch epoch: tunnels die  │        ▼
                    │          on every hop             │   fresh IPv6 /64
                    │                                    │
  opencode.log ────►│ watch.rs ── FreeLimit ──► agent.rs │
                    │                            │       │
  drafts.sqlite ◄───│ resume.rs ◄────────────────┘       │
  opencode run ◄────│ resume::continue_session           │
                    │                                    │
                    │ egress.rs ── cdn-cgi/trace ────────┤
                    │ warp.rs   ── warp-cli ─────────────┤
                    └────────────────────────────────────┘
```

## Modules

| File | Responsibility |
|---|---|
| `paths.rs` | Every platform-specific location, in one place. `%LOCALAPPDATA%` vs `~/Library/Application Support` vs XDG. |
| `state.rs` | `Settings` + `Runtime`, one JSON file, atomic write (temp → fsync → rename). |
| `warp.rs` | `warp-cli` as a typed interface: status, proxy port, protocol, rotate, reconnect. |
| `socks5.rs` | Minimal SOCKS5 client to WARP's loopback listener. No auth, ATYP 1/4/3, reply-code checking. |
| `proxy.rs` | HTTP `CONNECT` server. Allowlist, header cap, upstream failure → 502, tunnel death on hop. |
| `egress.rs` | Two-source probe (`cdn-cgi/trace` + `ipify`), `/64` comparison. `no_proxy()` so the "direct" probe is actually direct. |
| `watch.rs` | Byte-offset log tail with truncation detection. Classifies free-limit lines and extracts `ses_…` ids. |
| `resume.rs` | Narrow `DELETE` from `drafts.sqlite`, then `opencode run --session <id> continue` with proxy env. |
| `opencode.rs` | Read/merge/write `~/.config/opencode/service.json`, with a one-time backup. |
| `agent.rs` | The state machine: proxy + status loop + watch loop + hop orchestration + `Snapshot`. |
| `doctor.rs` | 12 checks with a remedy string each. Pure function of `Settings`. |
| `error.rs` | One enum, no `anyhow`, every variant carries what failed. |

## The hop

```
probe egress (through WARP)         → before
warp-cli protocol set masque
warp-cli proxy port 40000
warp-cli mode proxy
warp-cli tunnel rotate-keys         → new key pair, same registration
warp-cli tunnel endpoint reset
warp-cli disconnect
sleep 800ms
warp-cli connect                    → 45 s ceiling
poll until status == Connected && egress reachable
compare /64                         → same? rotate again, up to 3 passes
bump epoch                          → live tunnels close
persist                             → hops += 1
```

The epoch is a `tokio::sync::watch<u64>`. Every relay task holds a receiver and `select!`s on `epoch.changed()`. When it fires, the task drops both sockets. A tunnel opened on the old `/64` cannot outlive the hop — that is the entire point of the program, and it is one channel rather than a registry of sockets with a lifetime problem.

## Files touched

| Path | Access |
|---|---|
| `~/Library/Application Support/Hoppr/state.json` (mac) | read/write |
| `%LOCALAPPDATA%\Hoppr\state.json` (win) | read/write |
| `~/.config/opencode/service.json` | read/write, backed up to `…/Hoppr/service-backup/` first |
| `~/.local/share/opencode/log/opencode.log` | read, tailed by offset |
| `%APPDATA%\ai.opencode.desktop\drafts.sqlite` / `~/Library/Application Support/ai.opencode.desktop/drafts.sqlite` | read/write, `DELETE` only |

Nothing else. No registry keys beyond the optional autostart entry, no scheduled tasks, no services, no firewall rules.

## Threading

| Task | Cadence |
|---|---|
| proxy accept loop | per connection, spawned |
| status poll | 10 s |
| egress probe | 60 s |
| log tail | 500 ms |
| snapshot broadcast to UI | 1 s |

The UI receives snapshots as whole values, never diffs, and never awaits more than one IPC round trip. `get_snapshot` reads an `Arc<RwLock<Snapshot>>` clone — no I/O, no lock held across an await.

## Invariants

1. `proxy.rs` contains no call to the destination host. Only `socks5::connect`.
2. `Agent::hop` refuses to report success unless the `/64` changed.
3. `resume.rs` opens SQLite read-write and touches one table, one key set.
4. `opencode::wire` is idempotent and reversible.
5. `cfg(target_os)` appears in `paths.rs`, `warp.rs`, the window builder, and nowhere else.

## Testing

- **Unit** — 14 tests: header parsing, allowlist matching, authority defaults, classification, session extraction, `/64` comparison, settings round-trip.
- **Integration (manual, required before release)** — `hoppr doctor` on a machine with WARP registered, then `hoppr hop`, then confirm the printed address differs.
- **CI** — `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` on `macos-14`, `macos-13`, `windows-latest`.
