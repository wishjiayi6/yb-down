import { invoke } from "@tauri-apps/api/core";

/** 读取应用设置 JSON。 */
export function getAppSettings() {
  return invoke<Record<string, unknown>>("get_app_settings");
}

/** 保存应用设置 JSON。 */
export function setAppSettings(settings: Record<string, unknown>) {
  return invoke("set_app_settings", { settings });
}

export interface BiliCdnProbeResult {
  host: string;
  reachable: boolean;
  latencyMs?: number | null;
  error?: string | null;
}

/** 并发探测 B 站 CDN 节点延迟与连通性。 */
export function probeBiliCdnHosts(hosts: string[]) {
  return invoke<BiliCdnProbeResult[]>("probe_bili_cdn_hosts", { hosts });
}
