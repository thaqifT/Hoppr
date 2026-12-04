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
  last_hop_ms: number | null;
  last_hop_at: number | null;
  cooldown_remaining: number;
  wired: boolean;
  wiring_path: string;
  opencode_found: boolean;
  opencode_path: string | null;
  log_path: string;
  incidents: number;
  last_error: string | null;
  metrics: Metrics;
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

export type Check = {
  name: string;
  state: "Pass" | "Fail" | "Skip";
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
  openDataDir: () => invoke<void>("open_data_dir"),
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

export function ago(ms: number | null): string {
  if (!ms) return "never";
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  return `${Math.floor(s / 3600)}h ago`;
}
