# Audit

What was in OpenHop, what Hoppr does instead, and why.

The goal was not to soften OpenHop. It was to delete every mechanism that would make a user's antivirus, firewall, or network administrator object — and leave only the part that moves egress.

## Removed

| # | OpenHop behaviour | Where | Risk | Hoppr |
|---|---|---|---|---|
| 1 | Self-updater: fetch `openhop.cfd/latest.json`, download a new `.exe`, swap the running binary, re-exec | `updater.py`, `ed25519_verify.py` | Remote code execution by whoever holds that domain and key. Updates arrive without the user asking. | **Deleted.** There is no updater. You update the app the way you update any app: run the installer again. |
| 2 | Remote notices: poll `openhop.cfd/api/notices/live` every 15 min, render server-supplied HTML and ad media | `notices.py`, `ads_panel.py` | The author can push arbitrary UI and links into a signed app at any moment. | **Deleted.** Strings are compiled in. The only outbound hosts are Cloudflare's. |
| 3 | Patch `app.asar` of signed OpenCode Desktop to inject a banner and 65 KB of renderer JS | `desktop_brand.py`, `opencode_extras_js.py`, `opencode_extras.py` | Modifies a third-party signed bundle. Breaks its signature and its integrity check. | **Deleted.** Hoppr never touches another app's bundle. The UI lives in Hoppr's own window. |
| 4 | Copy itself to `%LOCALAPPDATA%\openhop` and register Scheduled Tasks `openhop-Keeper` / `openhop-Guard` | `openhop_app.py`, `install.ps1` | Persistence that survives uninstall. Classic dropper shape. | **Deleted.** One binary, one LaunchAgent/`Run` key for autostart, and the installer can remove it. |
| 5 | Create Windows Firewall rules named `OPENHOP_LEAKGUARD_*` | `ouc_firewall.py` | Requires admin, changes system security policy without a UI. | **Deleted.** Hoppr refuses to leak at its own proxy instead. |
| 6 | Upload hashed token counts to `openhop.cfd/api/rank` | `rank.py` | Silent telemetry tied to a machine identity. | **Deleted.** Counters are local, in `state.json`, and nobody reads them but you. |
| 7 | Bundle logs and upload them to the author | `report_bundle.py` | Ships session content off the machine. | **Deleted.** `hoppr doctor` prints to your terminal. You decide what to paste. |
| 8 | Keystroke injection via Win32 `SendKeys` / `xdotool` to bypass the limit in the running app | `auto_resume.py` | Synthesises input into another process. | **Replaced.** `opencode run --session <id> continue` — the documented CLI path, no synthetic input. |
| 9 | Ad panel and referral redirects | `ads_panel.py`, `notices.py` | Monetisation wired into the data path. | **Deleted.** |
| 10 | Bundled Tor, WireGuard, proxy pools, "turbo" | `tor_manager.py`, `wg_manager.py`, `proxy_chain.py`, `turbo.py` | Four more egress paths, each with its own persistence and privilege needs. | **Deleted.** One path: WARP. |

## Kept, rewritten

| OpenHop | Hoppr | Why |
|---|---|---|
| Local CONNECT proxy at `127.0.0.1:41987` (`zen_proxy.py`) | `crates/hoppr-core/src/proxy.rs` | This is the actual mechanism. Rewritten on `tokio`/`hyper` with a hard rule: no direct fallback. If WARP is down, the request fails — it never leaks your real address. |
| WARP control via `warp-cli` (`ouc_common.py`) | `crates/hoppr-core/src/warp.rs` | Same commands, typed, with timeouts and `CREATE_NO_WINDOW` on Windows. |
| Hop: rotate keys → reset endpoint → reconnect → verify | `agent::hop()` | Same sequence. Adds an egress `/64` comparison, so "connected" is not mistaken for "moved". |
| Log watcher | `crates/hoppr-core/src/watch.rs` | Byte-offset tail, 512 KiB per poll, truncation detection. |
| `drafts.sqlite` limit clearing | removed in beta.6 | The desktop app keeps no limit key in that database - the delete matched zero rows on every platform. The composer gate is renderer state and only a successful turn clears it. |
| Proxy wiring | `crates/hoppr-core/src/opencode.rs` | Writes `~/.config/opencode/service.json` — OpenCode's own env block. Backs up once, restores on unwire. |

## Replaced

| OpenHop | Hoppr |
|---|---|
| PyInstaller `.exe`, unsigned, ~80 MB | Rust binary, ~8 MB, Tauri shell |
| Python monolith, 260 KB in one file | 12 modules, ~2 500 lines total, 14 unit tests |
| Windows-only Win32 plumbing | `cfg(target_os)` in `paths.rs`, `warp.rs`, and the window builder only |
| Editing OpenCode's bundle | Writing OpenCode's own config file |

## Invariants this codebase holds

1. **Never a direct connection when a tunnel is expected.** `proxy.rs` returns 502; it has no `TcpStream::connect` to the destination.
2. **Never a silent address change.** `hop()` compares `/64`, and re-rotates if the first attempt lands on the same prefix.
3. **Never touch another app.** The only file Hoppr writes outside its own data directory is `~/.config/opencode/service.json`, and it backs that up first.
4. **Never phone home.** There is no host in the source other than `cloudflare.com`, `1.1.1.1`, `api64.ipify.org` (egress check), and the user's own `warp-cli`.
5. **Never persist outside the app.** No scheduled tasks, no services, no firewall rules, no PATH edits.

## Verify it yourself

```bash
# every outbound host in the source
grep -rn "https\?://" crates/ | grep -v "^.*://127.0.0.1"

# no child process other than warp-cli and opencode
grep -rn "Command::new" crates/

# the app's entire disk footprint outside its own folder
ls ~/.config/opencode/service.json
```
