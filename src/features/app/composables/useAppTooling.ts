import { listen, type UnlistenFn } from "../../../shared/tauri/events";
import { onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import type {
  BiliCollectionParseMode,
  BiliParseMode,
  ToolUpdateInfo,
  ToolUpdateMirror,
  ToolUpdateProgressEvent,
  ToolUpdateTarget,
  ToolUpdateState,
  YoutubeAuthStatus,
  YtDlpUpdateChannel
} from "../../downloader/types";
import { getSystemProxyEndpoint } from "../../../shared/tauri/auth";
import {
  getToolUpdateMirror,
  getYoutubeWebviewCookieFilePath
} from "../../../shared/tauri/environment";
import { resolveActiveProxySettings } from "../../downloader/composables/previewFlowRequestBuilders";
import { isRetryableToolUpdateError } from "../../downloader/composables/useDownloaderToolUpdates";
import {
  checkToolUpdate,
  chooseYoutubeCookiesFile as chooseYoutubeCookiesFileCommand,
  clearYoutubeLocalCookies as clearYoutubeLocalCookiesCommand,
  importYoutubeCookiesFile as importYoutubeCookiesFileCommand,
  importYoutubeBrowserCookies as importYoutubeBrowserCookiesCommand,
  installToolUpdate as installToolUpdateCommand,
  getYoutubeAuthSource,
  logoutYoutubeWebviewAuth as logoutYoutubeWebviewAuthCommand,
  openYoutubeLoginPage as openYoutubeLoginPageCommand,
  setActiveYtDlpChannel,
  setBiliCollectionParseMode,
  setBiliParseMode,
  setYoutubeAuthSource,
  setToolUpdateMirror,
  syncYoutubeWebviewCookies as syncYoutubeWebviewCookiesCommand
} from "../../../shared/tauri/tools";

interface SettingsState {
  youtubeCookieMode: "browser" | "file";
  youtubeCookiesFile: string;
  proxyMode: "none" | "system" | "http" | "https" | "socket";
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
  updateMirror: ToolUpdateMirror;
  ytDlpUpdateChannel: YtDlpUpdateChannel;
  biliParseMode: BiliParseMode;
  biliCollectionParseMode: BiliCollectionParseMode;
}

interface UseAppToolingOptions {
  settings: SettingsState;
  getCurrentUrl: () => string;
  actionMessage: Ref<string>;
  youtubeAuthStatus: Ref<YoutubeAuthStatus>;
  toolUpdates: Record<ToolUpdateTarget, ToolUpdateState>;
  refreshYoutubeAuthStatus: () => Promise<void>;
  invalidatePendingYoutubeAuthRefresh?: () => void;
  refreshYtDlpEnvironment: () => Promise<void>;
  refreshToolUpdate: (tool: ToolUpdateTarget, refreshOptions?: { force?: boolean }) => Promise<void>;
  appendLog?: (line: string) => void;
}

/** 创建工具更新状态的初始值。 */
function createToolUpdateState(tool: string, displayName: string): ToolUpdateState {
  return {
    tool,
    displayName,
    installedVersion: undefined,
    latestVersion: undefined,
    updateAvailable: false,
    message: "",
    checking: false,
    updating: false,
    progress: 0,
    progressMessage: ""
  };
}

const TOOL_UPDATE_RETRY_COUNT = 3;
const TOOL_UPDATE_RETRY_DELAY_MS = 1200;

function waitMs(ms: number) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

/** 规范化路径字符串以便做不区分大小写比较。 */
function normalizePath(value: string) {
  return value.trim().replace(/\\/g, "/").toLowerCase();
}

/**
 * 判断YouTube认证状态usable是否成立。
 */
function isYoutubeAuthStatusUsable(status: YoutubeAuthStatus) {
  return status.loggedIn || status.verificationLevel === "cookie_parsed";
}

/** 管理工具更新、YouTube Cookie 和 B 站解析方式相关操作。 */
export function useAppTooling(options: UseAppToolingOptions) {
  const {
    settings,
    getCurrentUrl,
    actionMessage,
    youtubeAuthStatus,
    toolUpdates,
    refreshYoutubeAuthStatus,
    invalidatePendingYoutubeAuthRefresh,
    refreshYtDlpEnvironment,
    refreshToolUpdate,
    appendLog
  } = options;

  const ytDlpStableUpdate = ref<ToolUpdateState>(createToolUpdateState("yt-dlp", "yt-dlp stable"));
  const ytDlpNightlyUpdate = ref<ToolUpdateState>(createToolUpdateState("yt-dlp", "yt-dlp nightly"));
  const ytDlpCheckGeneration: Record<YtDlpUpdateChannel, number> = {
    stable: 0,
    nightly: 0
  };
  const youtubeWebviewSyncing = ref(false);
  const youtubeCookieSource = ref<"webview" | "file">("file");
  const appUnlisteners: UnlistenFn[] = [];
  let startupUpdateCheckTimer: number | null = null;
  let youtubeAutoSyncTimer: number | null = null;
  let youtubeAutoSyncAttempts = 0;

  /** 更新当前 YouTube Cookie 来源并同步持久化。 */
  function setYoutubeCookieSource(
    value: "webview" | "file",
    persistedSource: "none" | "file" | "browser" | "webview" = value
  ) {
    youtubeCookieSource.value = value;
    void setYoutubeAuthSource(persistedSource);
  }

  /** 根据本地设置和实际路径恢复 YouTube Cookie 来源状态。 */
  async function restoreYoutubeCookieSource() {
    try {
      const storedSource = (await getYoutubeAuthSource()).source;
      youtubeCookieSource.value = storedSource === "webview" ? "webview" : "file";
    } catch (_) {
      // Fall back to path-based detection below.
    }

    const configuredPath = settings.youtubeCookiesFile.trim();
    if (!configuredPath) {
      youtubeCookieSource.value = "file";
      return false;
    }

    try {
      const webviewPath = (await getYoutubeWebviewCookieFilePath()).trim();
      if (webviewPath && normalizePath(configuredPath) === normalizePath(webviewPath)) {
        setYoutubeCookieSource("webview");
      }
    } catch (_) {
      // If the native path lookup fails, keep the stored source.
    }
  }

  /** 应用工具更新进度并处理允许回退的下载阶段。 */
  function applyToolUpdateProgress(target: ToolUpdateState, progress: number, message: string) {
    if (!target.updating && !target.checking) {
      return;
    }
    const isCheckPhaseMessage =
        message.includes("准备检查更新")
        || message.includes("正在检测本地")
        || message.includes("正在连接更新源")
        || message.includes("正在比对版本信息")
        || message.includes("检查更新完成");
    if (target.updating && isCheckPhaseMessage) {
      return;
    }
    const normalized = Math.max(0, Math.min(100, progress));
    const allowDecrease =
        message.includes("准备更新")
        || message.includes("等待其他工具更新完成")
        || message.includes("准备下载")
        || message.includes("开始下载")
        || message.includes("通过 ")
        || message.includes("正在下载")
        || message.includes("已连接下载源")
        || message.includes("等待 ")
        || message.includes("主下载源失败")
        || message.includes("主线路失败");
    target.progress = (target.updating || target.checking) && !allowDecrease
        ? Math.max(target.progress || 0, normalized)
        : normalized;
    target.progressMessage = message;
  }

  /** 检查指定 yt-dlp 通道的更新状态。 */
  async function refreshYtDlpChannelUpdate(channel: YtDlpUpdateChannel, refreshOptions?: { force?: boolean }) {
    const target = channel === "stable" ? ytDlpStableUpdate.value : ytDlpNightlyUpdate.value;
    if (target.updating || (target.checking && !refreshOptions?.force)) {
      return;
    }
    const generation = ++ytDlpCheckGeneration[channel];
    target.checking = true;
    target.progress = 5;
    target.progressMessage = "准备检查更新...";
    const activeProxy = resolveActiveProxySettings(settings);

    try {
      const info = await checkToolUpdate({
        tool: "yt-dlp",
        channel,
        mirror: settings.updateMirror,
        proxyMode: activeProxy.proxyMode,
        proxyAddress: activeProxy.proxyAddress,
        proxyPort: activeProxy.proxyPort,
        proxyUsername: activeProxy.proxyUsername,
        proxyPassword: activeProxy.proxyPassword
      });
      if (generation !== ytDlpCheckGeneration[channel]) {
        return;
      }
      if (target.updating) {
        target.checking = false;
        return;
      }
      const preservedInstalledVersion = info.installedVersion
        ?? (info.message && info.message !== "检测到可下载版本" ? target.installedVersion : undefined);
      Object.assign(target, info, {
        installedVersion: preservedInstalledVersion,
        displayName: `yt-dlp ${channel}`,
        checking: false,
        updating: false
      });
      target.progress = 0;
      target.progressMessage = "";
    } catch (error) {
      if (generation !== ytDlpCheckGeneration[channel]) {
        return;
      }
      target.checking = false;
      if (!target.updating) {
        target.progress = 0;
        target.progressMessage = "";
        target.message = `检查更新失败: ${String(error)}`;
      }
    }
  }

  /** 安装指定 yt-dlp 通道的更新。 */
  async function installYtDlpChannelUpdate(channel: YtDlpUpdateChannel) {
    const target = channel === "stable" ? ytDlpStableUpdate.value : ytDlpNightlyUpdate.value;
    if (target.updating) {
      return;
    }
    ytDlpCheckGeneration[channel] += 1;
    target.checking = false;
    target.updating = true;
    applyToolUpdateProgress(target, 0, "准备更新...");
    const activeProxy = resolveActiveProxySettings(settings);

    let lastError: unknown = undefined;

    for (let retryIndex = 0; retryIndex <= TOOL_UPDATE_RETRY_COUNT; retryIndex += 1) {
      try {
        const info = await installToolUpdateCommand({
          tool: "yt-dlp",
          channel,
          mirror: settings.updateMirror,
          proxyMode: activeProxy.proxyMode,
          proxyAddress: activeProxy.proxyAddress,
          proxyPort: activeProxy.proxyPort,
          proxyUsername: activeProxy.proxyUsername,
          proxyPassword: activeProxy.proxyPassword
        });
        Object.assign(target, info, {
          displayName: `yt-dlp ${channel}`,
          checking: false,
          updating: false,
          progress: 100,
          progressMessage: "更新完成"
        });
        actionMessage.value = `yt-dlp ${channel} 已更新`;
        appendLog?.(`yt-dlp ${channel} 已更新到 ${target.latestVersion || "最新版本"}`);
        await refreshYtDlpEnvironment();
        return;
      } catch (error) {
        lastError = error;
        if (retryIndex < TOOL_UPDATE_RETRY_COUNT && isRetryableToolUpdateError(error)) {
          const retryAttempt = retryIndex + 1;
          target.progress = 0;
          target.progressMessage = `更新失败，正在重试（${retryAttempt}/${TOOL_UPDATE_RETRY_COUNT}）...`;
          appendLog?.(`yt-dlp ${channel} 更新失败，正在重试（${retryAttempt}/${TOOL_UPDATE_RETRY_COUNT}）: ${String(error)}`);
          await waitMs(TOOL_UPDATE_RETRY_DELAY_MS);
          continue;
        }
        break;
      }
    }

    target.updating = false;
    target.progressMessage = "更新失败";
    target.message = `更新失败: ${String(lastError)}`;
    actionMessage.value = `yt-dlp ${channel} 更新失败: ${String(lastError)}`;
    appendLog?.(`yt-dlp ${channel} 更新失败: ${String(lastError)}`);
  }

  /** 切换 yt-dlp 更新通道并刷新环境信息。 */
  async function updateYtDlpUpdateChannel(value: YtDlpUpdateChannel) {
    settings.ytDlpUpdateChannel = value;
    try {
      await setActiveYtDlpChannel(value);
      await refreshYtDlpEnvironment();
      await Promise.allSettled([
        refreshYtDlpChannelUpdate("stable", { force: true }),
        refreshYtDlpChannelUpdate("nightly", { force: true })
      ]);
    } catch (error) {
      actionMessage.value = `切换 yt-dlp 通道失败: ${String(error)}`;
    }
  }

  /** 切换工具更新镜像并刷新更新状态。 */
  async function updateToolUpdateMirror(value: ToolUpdateMirror) {
    settings.updateMirror = value;
    try {
      await setToolUpdateMirror(value);
      await Promise.allSettled([
        refreshToolUpdate("ffmpeg", { force: true }),
        refreshToolUpdate("deno", { force: true }),
        refreshYtDlpChannelUpdate("stable", { force: true }),
        refreshYtDlpChannelUpdate("nightly", { force: true })
      ]);
    } catch (error) {
      actionMessage.value = `切换更新线路失败: ${String(error)}`;
    }
  }

  /** 切换 B 站解析方式并重置合集解析模式。 */
  async function updateBiliParseMode(value: BiliParseMode) {
    settings.biliParseMode = value;
    settings.biliCollectionParseMode = "detailed";
    try {
      await setBiliParseMode(value);
      await setBiliCollectionParseMode("detailed");
    } catch (error) {
      actionMessage.value = `切换 B 站解析方式失败: ${String(error)}`;
    }
  }

  /** 切换 B 站合集解析模式。 */
  async function updateBiliCollectionParseMode(value: BiliCollectionParseMode) {
    settings.biliCollectionParseMode = value;
    try {
      await setBiliCollectionParseMode(value);
    } catch (error) {
      actionMessage.value = `切换 B 站集合解析模式失败: ${String(error)}`;
    }
  }

  /** 清空本地保存的 YouTube Cookie 配置与状态。 */
  async function clearYoutubeCookies() {
    invalidatePendingYoutubeAuthRefresh?.();
    stopYoutubeAutoSync();
    settings.youtubeCookieMode = "file";
    settings.youtubeCookiesFile = "";
    setYoutubeCookieSource("file", "none");
    youtubeAuthStatus.value = {
      loggedIn: false,
      source: "none",
      message: "当前未检测 YouTube Cookie 状态"
    };
    try {
      await clearYoutubeLocalCookiesCommand();
      actionMessage.value = "已清除 YouTube Cookie 配置";
    } catch (error) {
      actionMessage.value = `清除本地 YouTube Cookie 失败: ${String(error)}`;
    }
  }

  /** 选择本地 YouTube cookies.txt 文件并刷新登录状态。 */
  async function pickYoutubeCookiesFile() {
    try {
      const selected = await chooseYoutubeCookiesFileCommand();
      if (!selected) {
        actionMessage.value = "已取消选择 YouTube cookies.txt";
        return;
      }
      settings.youtubeCookiesFile = selected;
      setYoutubeCookieSource("file");
      await refreshYoutubeAuthStatus();
      actionMessage.value = isYoutubeAuthStatusUsable(youtubeAuthStatus.value)
          ? `已从本地 cookies.txt 登录 YouTube: ${selected}`
          : `已读取本地 cookies.txt，但登录校验未通过: ${youtubeAuthStatus.value.message ?? "未识别到有效登录态"}`;
    } catch (error) {
      actionMessage.value = `选择 YouTube cookies.txt 失败: ${String(error)}`;
    }
  }

  /** 导入指定路径的 YouTube cookies.txt 文件。 */
  async function importYoutubeCookiesFile(path: string) {
    const trimmedPath = path.trim();
    if (!trimmedPath) {
      actionMessage.value = "请选择 YouTube cookies.txt";
      return;
    }

    try {
      const importedPath = (await importYoutubeCookiesFileCommand(trimmedPath)).trim();
      settings.youtubeCookiesFile = importedPath;
      setYoutubeCookieSource("file");
      await refreshYoutubeAuthStatus();
      actionMessage.value = isYoutubeAuthStatusUsable(youtubeAuthStatus.value)
          ? `已导入 YouTube cookies.txt: ${importedPath}`
          : `已导入 YouTube cookies.txt，但登录校验未通过: ${youtubeAuthStatus.value.message ?? "未识别到有效登录态"}`;
    } catch (error) {
      actionMessage.value = `导入 YouTube cookies.txt 失败: ${String(error)}`;
    }
  }

  /** 从浏览器提取 YouTube Cookie 并导入当前配置。 */
  async function importYoutubeBrowserCookies(browser: string, profile?: string) {
    const normalizedBrowser = browser.trim();
    if (!normalizedBrowser) {
      actionMessage.value = "请选择需要提取 YouTube Cookie 的浏览器";
      throw new Error("请选择需要提取 YouTube Cookie 的浏览器");
    }

    const previousCookieMode = settings.youtubeCookieMode;
    const previousCookiesFile = settings.youtubeCookiesFile;
    const previousCookieSource = youtubeCookieSource.value;
    const hadPreviousUsableAuth = isYoutubeAuthStatusUsable(youtubeAuthStatus.value);

    try {
      const result = await importYoutubeBrowserCookiesCommand({
        browser: normalizedBrowser,
        profile: profile?.trim() || undefined
      });
      for (const line of result.logs || []) {
        actionMessage.value = line;
      }
      const importedPath = result.path.trim();
      if (!importedPath) {
        actionMessage.value = `未从 ${normalizedBrowser} 导入到有效 YouTube Cookie`;
        return "";
      }
      settings.youtubeCookieMode = "file";
      settings.youtubeCookiesFile = importedPath;
      setYoutubeCookieSource("file", "browser");
      await refreshYoutubeAuthStatus();
      if (!isYoutubeAuthStatusUsable(youtubeAuthStatus.value)) {
        const failedReason = youtubeAuthStatus.value.message ?? "未识别到有效登录态";
        if (hadPreviousUsableAuth && previousCookiesFile.trim()) {
          settings.youtubeCookieMode = previousCookieMode;
          settings.youtubeCookiesFile = previousCookiesFile;
          setYoutubeCookieSource(previousCookieSource);
          await refreshYoutubeAuthStatus();
          actionMessage.value = `从 ${normalizedBrowser} 导入的 YouTube Cookie 未通过校验（${failedReason}），已保留原登录状态`;
        } else {
          actionMessage.value = `已从 ${normalizedBrowser} 读取 YouTube Cookie，但校验未通过: ${failedReason}`;
        }
        return "";
      }
      actionMessage.value = `已从 ${normalizedBrowser} 导入 YouTube Cookie`;
      return importedPath;
    } catch (error) {
      actionMessage.value = `从浏览器提取 YouTube Cookie 失败: ${String(error)}`;
      throw error;
    }
  }

  /** 读取当前可用的 YouTube cookies.txt 路径。 */
  async function exportYoutubeCookiesTxt() {
    try {
      const importedPath = (await getYoutubeWebviewCookieFilePath()).trim();
      if (!importedPath) {
        actionMessage.value = "未找到可导出的 YouTube cookies.txt";
        return;
      }
      actionMessage.value = `当前 YouTube cookies.txt: ${importedPath}`;
    } catch (error) {
      actionMessage.value = `读取 YouTube cookies.txt 失败: ${String(error)}`;
    }
  }

  let youtubeAuthSyncEpoch = 0;

  /** 同步当前 YouTube 登录窗口的 Cookie 到本地文件。 */
  async function syncYoutubeWebviewCookies() {
    if (youtubeWebviewSyncing.value) {
      return;
    }

    const epoch = youtubeAuthSyncEpoch;
    youtubeWebviewSyncing.value = true;
    const previousCookiesFile = settings.youtubeCookiesFile;
    const previousCookieSource = youtubeCookieSource.value;
    try {
      const importedPath = (await syncYoutubeWebviewCookiesCommand()).trim()
          || (await getYoutubeWebviewCookieFilePath()).trim();
      if (epoch !== youtubeAuthSyncEpoch) {
        return;
      }
      if (importedPath) {
        settings.youtubeCookiesFile = importedPath;
        setYoutubeCookieSource("webview");
        await refreshYoutubeAuthStatus();
        if (epoch !== youtubeAuthSyncEpoch) {
          return;
        }
        if (!isYoutubeAuthStatusUsable(youtubeAuthStatus.value)) {
          settings.youtubeCookiesFile = previousCookiesFile;
          setYoutubeCookieSource(previousCookieSource);
          if (previousCookiesFile.trim()) {
            await refreshYoutubeAuthStatus();
          } else {
            youtubeAuthStatus.value = {
              loggedIn: false,
              source: "none",
              message: "YouTube 登录窗口尚未登录，未保存 Cookie 配置"
            };
          }
        }
      }
      if (epoch !== youtubeAuthSyncEpoch) {
        return;
      }
      actionMessage.value = isYoutubeAuthStatusUsable(youtubeAuthStatus.value)
          ? "已同步当前登录窗口的 YouTube Cookie"
          : `YouTube 登录窗口尚未登录，未保存 Cookie 配置: ${youtubeAuthStatus.value.message ?? "未识别到有效登录态"}`;
    } catch (error) {
      if (epoch === youtubeAuthSyncEpoch) {
        actionMessage.value = `同步当前登录窗口 Cookie 失败: ${String(error)}`;
      }
    } finally {
      youtubeWebviewSyncing.value = false;
    }
  }

  /** 静默同步 YouTube WebView Cookie，并返回是否已登录。 */
  async function syncYoutubeWebviewCookiesSilently() {
    if (youtubeWebviewSyncing.value) {
      return false;
    }

    const epoch = youtubeAuthSyncEpoch;
    youtubeWebviewSyncing.value = true;
    const previousCookiesFile = settings.youtubeCookiesFile;
    const previousCookieSource = youtubeCookieSource.value;
    try {
      const importedPath = (await syncYoutubeWebviewCookiesCommand()).trim()
          || (await getYoutubeWebviewCookieFilePath()).trim();
      if (epoch !== youtubeAuthSyncEpoch) {
        return false;
      }
      if (importedPath) {
        settings.youtubeCookiesFile = importedPath;
        setYoutubeCookieSource("webview");
        await refreshYoutubeAuthStatus();
        if (epoch !== youtubeAuthSyncEpoch) {
          return false;
        }
        if (!isYoutubeAuthStatusUsable(youtubeAuthStatus.value)) {
          settings.youtubeCookiesFile = previousCookiesFile;
          setYoutubeCookieSource(previousCookieSource);
          if (previousCookiesFile.trim()) {
            await refreshYoutubeAuthStatus();
          } else {
            youtubeAuthStatus.value = {
              loggedIn: false,
              source: "none",
              message: "YouTube 登录窗口尚未登录，未保存 Cookie 配置"
            };
          }
        }
      }
      return epoch === youtubeAuthSyncEpoch && isYoutubeAuthStatusUsable(youtubeAuthStatus.value);
    } catch (_) {
      return false;
    } finally {
      youtubeWebviewSyncing.value = false;
    }
  }

  /** 停止自动同步 YouTube Cookie 的定时任务。 */
  function stopYoutubeAutoSync() {
    if (youtubeAutoSyncTimer !== null) {
      window.clearInterval(youtubeAutoSyncTimer);
      youtubeAutoSyncTimer = null;
    }
  }

  /** 启动定时自动同步 YouTube 登录窗口 Cookie。 */
  function startYoutubeAutoSync(forceResync = false) {
    stopYoutubeAutoSync();
    youtubeAutoSyncAttempts = 0;
    let needsInitialResync = forceResync;
    youtubeAutoSyncTimer = window.setInterval(() => {
      youtubeAutoSyncAttempts += 1;
      if (
        youtubeAutoSyncAttempts > 60
        || (!needsInitialResync && isYoutubeAuthStatusUsable(youtubeAuthStatus.value))
      ) {
        stopYoutubeAutoSync();
        return;
      }

      void syncYoutubeWebviewCookiesSilently().then((loggedIn) => {
        if (loggedIn) {
          needsInitialResync = false;
          actionMessage.value = "已自动同步 YouTube 登录窗口 Cookie";
          stopYoutubeAutoSync();
        }
      });
    }, 3000);
  }

  /** 打开指定目标的 YouTube 登录页面。 */
  async function openYoutubeLoginPage(target: "youtube" | "google" | "studio") {
    const labelMap = {
      youtube: "YouTube",
      google: "Google",
      studio: "Studio"
    } as const;

    try {
      await openYoutubeLoginPageCommand(target);
      startYoutubeAutoSync(true);
      actionMessage.value = `已打开 ${labelMap[target]} 登录窗口`;
    } catch (error) {
      actionMessage.value = `打开 YouTube 登录窗口失败: ${String(error)}`;
    }
  }

  async function openYoutubeVerificationWindow() {
    const currentUrl = getCurrentUrl().trim();
    if (!currentUrl) {
      actionMessage.value = "当前没有可用的 YouTube 链接";
      return;
    }

    try {
      await openYoutubeLoginPageCommand("verify", currentUrl);
      startYoutubeAutoSync(true);
      actionMessage.value = "已打开当前链接验证窗口";
    } catch (error) {
      actionMessage.value = `打开验证窗口失败: ${String(error)}`;
    }
  }

  /** 退出 YouTube WebView 登录并清理本地状态。 */
  async function logoutYoutubeWebviewAuth() {
    youtubeAuthSyncEpoch += 1;
    invalidatePendingYoutubeAuthRefresh?.();
    stopYoutubeAutoSync();
    settings.youtubeCookiesFile = "";
    setYoutubeCookieSource("file", "none");
    youtubeAuthStatus.value = {
      loggedIn: false,
      source: "none",
      message: "已退出 YouTube WebView 账号并清除本地 Cookie"
    };

    try {
      await logoutYoutubeWebviewAuthCommand();
      actionMessage.value = "已打开 YouTube 退出页面，并清除本地 YouTube Cookie";
    } catch (error) {
      actionMessage.value = `已清除前端 YouTube 登录状态，本地清理可能未完全成功: ${String(error)}`;
    }
  }

  /** 读取系统代理端点信息供界面自动填充。 */
  async function fillProxyFromSystem(mode?: string) {
    const targetMode = mode ?? settings.proxyMode;
    if (targetMode !== "http" && targetMode !== "https" && targetMode !== "socket") {
      return;
    }

    try {
      const endpoint = await getSystemProxyEndpoint(targetMode === "socket" ? "socket" : "http");
      if (!endpoint || !endpoint.address.trim() || !endpoint.port.trim()) {
        return;
      }

      return endpoint;
    } catch (_) {
      return;
    }
  }

  onMounted(() => {
    let unmounted = false;
    appUnlisteners.push(() => {
      unmounted = true;
    });
    void restoreYoutubeCookieSource();

    void listen<ToolUpdateProgressEvent>("tool-update://progress", (event) => {
      if (event.payload.tool === "deno") {
        applyToolUpdateProgress(toolUpdates.deno, event.payload.progress, event.payload.message);
        return;
      }

      if (event.payload.tool === "ffmpeg") {
        applyToolUpdateProgress(toolUpdates.ffmpeg, event.payload.progress, event.payload.message);
        return;
      }

      const channel = event.payload.channel === "nightly" ? "nightly" : "stable";
      const target = channel === "stable" ? ytDlpStableUpdate.value : ytDlpNightlyUpdate.value;
      applyToolUpdateProgress(target, event.payload.progress, event.payload.message);
    }).then((unlisten) => {
      if (unmounted) {
        unlisten();
        return;
      }
      appUnlisteners.push(unlisten);
    });

    void (async () => {
      try {
        settings.updateMirror = await getToolUpdateMirror();
      } catch (_) {
        settings.updateMirror = "cloudflare";
      }
      if (unmounted) {
        return;
      }
      startupUpdateCheckTimer = window.setTimeout(() => {
        if (unmounted) {
          return;
        }
        void Promise.allSettled([
          refreshToolUpdate("ffmpeg"),
          refreshToolUpdate("deno"),
          refreshYtDlpChannelUpdate("stable"),
          refreshYtDlpChannelUpdate("nightly")
        ]);
      }, 1500);
    })();
  });

  onBeforeUnmount(() => {
    if (startupUpdateCheckTimer !== null) {
      window.clearTimeout(startupUpdateCheckTimer);
      startupUpdateCheckTimer = null;
    }
    stopYoutubeAutoSync();
    while (appUnlisteners.length) {
      const unlisten = appUnlisteners.pop();
      unlisten?.();
    }
  });

  return {
    ytDlpStableUpdate,
    ytDlpNightlyUpdate,
    youtubeWebviewSyncing,
    youtubeCookieSource,
    clearYoutubeCookies,
    pickYoutubeCookiesFile,
    importYoutubeCookiesFile,
    importYoutubeBrowserCookies,
    exportYoutubeCookiesTxt,
    syncYoutubeWebviewCookies,
    openYoutubeLoginPage,
    openYoutubeVerificationWindow,
    logoutYoutubeWebviewAuth,
    fillProxyFromSystem,
    refreshYtDlpChannelUpdate,
    installYtDlpChannelUpdate,
    updateYtDlpUpdateChannel,
    updateToolUpdateMirror,
    updateBiliParseMode,
    updateBiliCollectionParseMode
  };
}
