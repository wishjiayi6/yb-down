import type { Ref } from "vue";
import type {
  ToolUpdateMirror,
  ToolUpdateTarget,
  ToolUpdateState,
  YtDlpUpdateChannel
} from "../types";
import {
  checkToolUpdate,
  installToolUpdate as installToolUpdateCommand
} from "../../../shared/tauri/tools";
import { resolveActiveProxySettings } from "./previewFlowRequestBuilders";

interface SettingsState {
  proxyMode: "none" | "system" | "http" | "https" | "socket";
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
  ytDlpUpdateChannel: YtDlpUpdateChannel;
  updateMirror: ToolUpdateMirror;
}

interface UseDownloaderToolUpdatesOptions {
  toolUpdates: Record<ToolUpdateTarget, ToolUpdateState>;
  settings: SettingsState;
  actionMessage: Ref<string>;
  appendLog: (line: string) => void;
  refreshEnvironment: () => Promise<void>;
}

const TOOL_UPDATE_RETRY_COUNT = 3;
const TOOL_UPDATE_RETRY_DELAY_MS = 1200;

/** 判断工具更新失败是否属于可重试的瞬时网络错误。 */
export function isRetryableToolUpdateError(error: unknown): boolean {
  const text = String(error ?? "").toLowerCase();
  return !(
    text.includes("代理配置不完整")
    || text.includes("代理地址无效")
    || text.includes("不支持的工具类型")
    || text.includes("暂不支持自动安装")
    || text.includes("正在被占用")
    || text.includes("仍在被占用")
    || text.includes("重启 bgutil provider 失败")
    || text.includes("已更新，但")
    || text.includes("未找到")
    || text.includes("404")
    || text.includes("403")
    || text.includes("rate limit")
  );
}

function waitMs(ms: number) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

/** 管理 yt-dlp 和 ffmpeg 的更新检查与安装流程。 */
export function useDownloaderToolUpdates(options: UseDownloaderToolUpdatesOptions) {
  const {
    toolUpdates,
    settings,
    actionMessage,
    appendLog,
    refreshEnvironment
  } = options;

  const checkGenerationByTool: Record<ToolUpdateTarget, number> = {
    "yt-dlp": 0,
    ffmpeg: 0,
    deno: 0
  };

  /** 检查指定工具的可用更新信息。 */
  async function refreshToolUpdate(tool: ToolUpdateTarget, refreshOptions?: { force?: boolean }) {
    const current = toolUpdates[tool];
    if (current.updating || (current.checking && !refreshOptions?.force)) {
      return;
    }
    const generation = ++checkGenerationByTool[tool];
    current.checking = true;
    current.progress = 5;
    current.progressMessage = "准备检查更新...";
    const activeProxy = resolveActiveProxySettings(settings);

    try {
      const info = await checkToolUpdate({
        tool,
        channel: tool === "yt-dlp" ? settings.ytDlpUpdateChannel : undefined,
        mirror: settings.updateMirror,
        proxyMode: activeProxy.proxyMode,
        proxyAddress: activeProxy.proxyAddress,
        proxyPort: activeProxy.proxyPort,
        proxyUsername: activeProxy.proxyUsername,
        proxyPassword: activeProxy.proxyPassword
      });
      if (generation !== checkGenerationByTool[tool]) {
        return;
      }
      if (current.updating) {
        current.checking = false;
        return;
      }
      const preservedInstalledVersion = info.installedVersion
        ?? (info.message && info.message !== "检测到可下载版本" ? current.installedVersion : undefined);
      Object.assign(current, info, {
        installedVersion: preservedInstalledVersion,
        checking: false,
        updating: false
      });
      current.progress = 0;
      current.progressMessage = "";
    } catch (error) {
      if (generation !== checkGenerationByTool[tool]) {
        return;
      }
      current.checking = false;
      if (!current.updating) {
        current.progress = 0;
        current.progressMessage = "";
        current.message = `检查更新失败: ${String(error)}`;
      }
    }
  }

  /** 安装指定工具的更新并刷新环境状态。 */
  async function installToolUpdate(tool: ToolUpdateTarget) {
    const current = toolUpdates[tool];
    if (current.updating) {
      return;
    }
    checkGenerationByTool[tool] += 1;
    current.checking = false;
    current.updating = true;
    current.progress = 0;
    current.progressMessage = "准备更新...";
    const activeProxy = resolveActiveProxySettings(settings);

    let lastError: unknown = undefined;

    for (let retryIndex = 0; retryIndex <= TOOL_UPDATE_RETRY_COUNT; retryIndex += 1) {
      try {
        const info = await installToolUpdateCommand({
          tool,
          channel: tool === "yt-dlp" ? settings.ytDlpUpdateChannel : undefined,
          mirror: settings.updateMirror,
          proxyMode: activeProxy.proxyMode,
          proxyAddress: activeProxy.proxyAddress,
          proxyPort: activeProxy.proxyPort,
          proxyUsername: activeProxy.proxyUsername,
          proxyPassword: activeProxy.proxyPassword
        });
        Object.assign(current, info, {
          checking: false,
          updating: false
        });
        current.progress = 100;
        current.progressMessage = "更新完成";
        actionMessage.value = `${current.displayName} 已更新`;
        appendLog(`${current.displayName} 已更新到 ${current.latestVersion || "最新版本"}`);
        await refreshEnvironment();
        return;
      } catch (error) {
        lastError = error;
        if (retryIndex < TOOL_UPDATE_RETRY_COUNT && isRetryableToolUpdateError(error)) {
          const retryAttempt = retryIndex + 1;
          current.progress = 0;
          current.progressMessage = `更新失败，正在重试（${retryAttempt}/${TOOL_UPDATE_RETRY_COUNT}）...`;
          appendLog(`${current.displayName} 更新失败，正在重试（${retryAttempt}/${TOOL_UPDATE_RETRY_COUNT}）: ${String(error)}`);
          await waitMs(TOOL_UPDATE_RETRY_DELAY_MS);
          continue;
        }
        break;
      }
    }

    current.updating = false;
    current.progressMessage = "更新失败";
    current.message = `更新失败: ${String(lastError)}`;
    actionMessage.value = `${current.displayName} 更新失败: ${String(lastError)}`;
    appendLog(`${current.displayName} 更新失败: ${String(lastError)}`);
  }

  return {
    refreshToolUpdate,
    installToolUpdate
  };
}
