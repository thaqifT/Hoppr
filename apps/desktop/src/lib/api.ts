import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Egress = {
  ip: string;
  ipv4: string | null;
  ipv6: string | null;
  warp: boolean;
  colo: string | null;
};

export type Metrics = {
  accepted: number;
  tunnels: number;
  refused_host: number;
  upstream_errors: number;
  bytes_up: number;
  bytes_down: number;
};

/** Totals read straight out of OpenCode's own database. */
export type Usage = {
  chats: number;
  projects: number;
  input: number;
  output: number;
  reasoning: number;
  cache_read: number;
  cache_write: number;
  total: number;
  cost: number;
};

/** One completed rotation. */
export type HopRecord = {
  at: number;
  ms: number;
  moved: boolean;
};

/** What happened in the timeline. */
export type EventKind = "limit" | "hop" | "continue" | "error";

export type TimelineEvent = {
  at: number;
  kind: EventKind;
  ms: number;
  moved: boolean;
  before: string | null;
  after: string | null;
  colo: string | null;
  message: string | null;
};

/** A recent top-level OpenCode conversation, read from its own database. */
export type SessionSummary = {
  id: string;
  title: string;
  directory: string;
  updated_at: number;
  model: string | null;
  cost: number;
  tokens: number;
};

/** The last `continue` Hoppr sent, and whether it landed. */
export type ResumeRecord = {
  at: number;
  session: string;
  ok: boolean;
  ms: number;
  message: string;
  log: string | null;
};

/** Whether OpenCode's "Free limit reached" card has been switched off. */
export type PatchState = "patched" | "original" | "missing" | "refused";

export type PatchReport = {
  state: PatchState;
  app: string | null;
  asar: string | null;
  message: string;
  resigned: boolean;
};

export type Snapshot = {
  running: boolean;
  platform: string;
  version: string;
  warp_connected: boolean;
  warp_version: string | null;
  proxy_port: number;
  warp_proxy_port: number;
  allowlist_only: boolean;
  egress: Egress | null;
  hops: number;
  last_hop_ms: number;
  last_hop_at: number;
  history: HopRecord[];
  events: TimelineEvent[];
  auto_hop: boolean;
  egress_since: number;
  cooldown_remaining: number;
  wired: boolean;
  wiring_path: string;
  wiring_url: string | null;
  opencode_found: boolean;
  opencode_path: string | null;
  log_path: string;
  data_dir: string;
  incidents: number;
  last_error: string | null;
  last_resume: ResumeRecord | null;
  burnt: number;
  metrics: Metrics;
  usage: Usage | null;
  banner: PatchReport;
  started_at: number;
  updated_at: number;
};

export type HopReport = {
  ok: boolean;
  verified: boolean;
  before: string | null;
  after: string | null;
  moved: boolean;
  ms: number;
  message: string;
};

// Rust serialises CheckState with #[serde(rename_all = "lowercase")], so the
// wire values are lower case. These used to be "Pass" | "Fail" | "Skip", which
// made every comparison in the view miss and the doctor render all dashes.
export type CheckState = "pass" | "fail" | "skip";

export type Check = {
  name: string;
  state: CheckState;
  detail: string;
  remedy: string | null;
};

export type Settings = {
  warp_proxy_port: number;
  hoppr_proxy_port: number;
  allowlist_only: boolean;
  auto_hop: boolean;
  hop_cooldown_secs: number;
  rotate_on_stale: boolean;
  hide_on_close: boolean;
  launch_at_login: boolean;
  chime: boolean;
  verify_ip: boolean;
  hide_limit_banner: boolean;
};

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  hop: () => invoke<HopReport>("hop_now"),
  doctor: () => invoke<Check[]>("run_doctor"),
  save: (settings: Settings) => invoke<void>("save_settings", { settings }),
  settings: () => invoke<Settings>("get_settings"),
  wire: () => invoke<void>("wire_opencode"),
  unwire: () => invoke<void>("unwire_opencode"),
  resume: () => invoke<string>("resume_last"),
  recentSessions: () => invoke<SessionSummary[]>("recent_sessions"),
  resumeSession: (session: string) => invoke<string>("resume_session", { session }),
  diagnostics: () => invoke<string>("diagnostics"),
  setLimitBanner: (hide: boolean) => invoke<PatchReport>("set_limit_banner", { hide }),
  tailLog: (lines: number) => invoke<string[]>("tail_log", { lines }),
  openDataDir: () => invoke<void>("open_data_dir"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  quit: () => invoke<void>("quit_app"),
};

export async function onState(fn: (s: Snapshot) => void): Promise<UnlistenFn> {
  return listen<Snapshot>("state", (e) => fn(e.payload));
}

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1048576).toFixed(1)} MB`;
  return `${(n / 1073741824).toFixed(2)} GB`;
}

export function human(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}K`;
  return `${n}`;
}

export function ago(ms: number | null): string {
  if (!ms) return "never";
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}
