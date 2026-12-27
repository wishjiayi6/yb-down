import type { Ref } from "vue";
import type {
  BiliCollectionParseMode,
  BiliParseMode,
  GpuInfo,
  HardwareAccelOption,
  ToolUpdateMirror,
  YtDlpUpdateChannel
} from "../types";
import {
  checkYtDlp,
  getActiveYtDlpChannel,
  getBiliCollectionParseMode,
  getBiliParseMode,
  getGpuInfos,
  getHardwareAccels,
  getToolUpdateMirror,
  getYoutubeWebviewCookieFilePath
} from "../../../shared/tauri/environment";

/** 环境相关设置状态 */
interface SettingsState {
  ytDlpUpdateChannel: YtDlpUpdateChannel;
  updateMirror: ToolUpdateMirror;
  biliParseMode: BiliParseMode;
  biliCollectionParseMode: BiliCollectionParseMode;
  hardwareAccel: string;
  youtubeCookiesFile: string;
}

/** 下载器环境信息组合式函数的选项配置 */
interface UseDownloaderEnvironmentOptions {
  settings: SettingsState;
  ytDlpVersion: Ref<string>;
  hardwareAccelOptions: Ref<HardwareAccelOption[]>;
  gpuInfos: Ref<GpuInfo[]>;
  buildHardwareAccelOptions: (values: string[]) => HardwareAccelOption[];
  refreshToolUpdate?: (tool: "yt-dlp" | "ffmpeg" | "deno") => Promise<void>;
  loadCachedBiliAuthStatus: () => Promise<void>;
  refreshBiliAuthStatus: () => Promise<void>;
  refreshYoutubeAuthStatus: () => Promise<void>;
}

/**
 * 下载器环境信息组合式函数。
 * 负责从后端获取并刷新运行环境信息，包括 yt-dlp 更新通道、镜像源、
 * 哔哩哔哩解析模式、硬件加速选项、GPU 信息和 YouTube Cookie 路径等。
 *
 * @param options - 包含设置状态引用和刷新回调的配置对象
 * @returns 刷新全部环境信息和仅刷新 yt-dlp 环境的函数
 */
export function useDownloaderEnvironment(options: UseDownloaderEnvironmentOptions) {
  const {
    settings,
    ytDlpVersion,
    hardwareAccelOptions,
    gpuInfos,
    buildHardwareAccelOptions,
    loadCachedBiliAuthStatus,
    refreshBiliAuthStatus,
    refreshYoutubeAuthStatus
  } = options;

  /**
   * 刷新全部运行环境信息。
   * 依次从后端获取 yt-dlp 更新通道、镜像源、哔哩哔哩解析模式、
   * 硬件加速列表、GPU 信息和 YouTube Cookie 路径，然后刷新认证状态。
   * `checkYtDlp` 被移出启动关键路径，改为界面显示后后台执行。
   */
  async function refreshEnvironment() {
    const [
      channelResult,
      mirrorResult,
      biliModeResult,
      biliCollectionModeResult,
      hardwareAccelsResult,
      gpuInfosResult
    ] = await Promise.allSettled([
      getActiveYtDlpChannel(),
      getToolUpdateMirror(),
      getBiliParseMode(),
      getBiliCollectionParseMode(),
      getHardwareAccels(),
      getGpuInfos()
    ]);

    settings.ytDlpUpdateChannel = channelResult.status === "fulfilled" ? channelResult.value : "stable";
    settings.updateMirror = mirrorResult.status === "fulfilled" ? mirrorResult.value : "cloudflare";
    settings.biliParseMode = biliModeResult.status === "fulfilled" ? biliModeResult.value : "official";
    settings.biliCollectionParseMode = biliCollectionModeResult.status === "fulfilled" ? biliCollectionModeResult.value : "detailed";
    hardwareAccelOptions.value = buildHardwareAccelOptions(
      hardwareAccelsResult.status === "fulfilled" ? hardwareAccelsResult.value : []
    );
    gpuInfos.value = gpuInfosResult.status === "fulfilled" ? gpuInfosResult.value : [];

    if (!hardwareAccelOptions.value.some((item) => item.value === settings.hardwareAccel)) {
      settings.hardwareAccel = "disabled";
    }

    if (!settings.youtubeCookiesFile.trim()) {
      try {
        settings.youtubeCookiesFile = await getYoutubeWebviewCookieFilePath();
      } catch (_) {
        settings.youtubeCookiesFile = "";
      }
    }

    await Promise.allSettled([
      loadCachedBiliAuthStatus(),
      refreshYoutubeAuthStatus()
    ]);
  }

  /**
   * 仅刷新 yt-dlp 本地版本号。
   * 通道更新状态由 useAppTooling 按 stable/nightly 独立维护，避免重复触发检查更新。
   */
  async function refreshYtDlpEnvironment() {
    try {
      ytDlpVersion.value = await checkYtDlp();
    } catch (error) {
      ytDlpVersion.value = `不可用: ${String(error)}`;
    }
  }

  return {
    refreshEnvironment,
    refreshYtDlpEnvironment
  };
}
