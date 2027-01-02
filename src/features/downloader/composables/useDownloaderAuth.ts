import type { Ref } from "vue";
import type {
  BiliAuthStatus,
  BiliSmsPrepare,
  HardwareAccelOption,
  ProxyMode,
  YoutubeAuthStatus
} from "../types";
import { recommendHardwareAccelMode } from "../utils/hardwareAccel";
import {
  getBiliAuthStatus,
  getBiliBrowserAuthStatus,
  getBiliCookieFilePath,
  getSystemProxyEndpoint,
  getYoutubeCookieFileAuthStatus,
  refreshBiliAuthStatus as refreshBiliAuthStatusCommand,
  loginBiliWithSms as loginBiliWithSmsCommand,
  logoutBiliAuth as logoutBiliAuthCommand,
  pollBiliQrLogin,
  prepareBiliSmsLogin as prepareBiliSmsLoginCommand,
  sendBiliSmsCode as sendBiliSmsCodeCommand,
  startBiliQrLogin as startBiliQrLoginCommand
} from "../../../shared/tauri/auth";
import {
  getYoutubeCookieFilePath,
  getYoutubeWebviewCookieFilePath
} from "../../../shared/tauri/environment";
import {
  chooseBiliCookiesFile as chooseBiliCookiesFileCommand,
  importBiliCookiesFile as importBiliCookiesFileCommand,
  syncYoutubeWebviewCookies as syncYoutubeWebviewCookiesCommand
} from "../../../shared/tauri/tools";
import { resolveActiveProxySettings } from "./previewFlowRequestBuilders";

function normalizePath(value: string) {
  return value.trim().replace(/\\/g, "/").toLowerCase();
}

function shouldAutoResyncYoutubeWebviewAuth(status: YoutubeAuthStatus) {
  if (status.loggedIn) {
    return false;
  }
  const message = status.message?.trim() || "";
  return message.includes("已失效")
    || message.includes("重新登录")
    || message.includes("未确认登录");
}

/** 认证相关设置状态 */
interface BiliQrLoginState {
  loading: boolean;
  polling: boolean;
  qrcodeKey: string;
  url: string;
  status: string;
  message: string;
}

interface SettingsState {
  biliCookieMode: "browser" | "file";
  biliCookiesFromBrowser: string;
  biliCookiesFromBrowserProfile: string;
  biliCookiesFile: string;
  youtubeCookiesFile: string;
  proxyMode: ProxyMode;
  httpsProxyAddress: string;
  httpsProxyPort: string;
  httpsProxyUsername: string;
  httpsProxyPassword: string;
  socketProxyAddress: string;
  socketProxyPort: string;
  socketProxyUsername: string;
  socketProxyPassword: string;
}

interface BiliSmsFormState {
  countryCode: string;
  phone: string;
  challenge: string;
  validate: string;
  seccode: string;
  token: string;
  code: string;
  captchaKey: string;
  sending: boolean;
  submitting: boolean;
  cooldownSeconds?: number;
  message: string;
}

interface GpuInfoLike {
  name: string;
  videoProcessor?: string;
}

interface UseDownloaderAuthOptions {
  settings: SettingsState;
  biliAuthStatus: Ref<BiliAuthStatus>;
  youtubeAuthStatus: Ref<YoutubeAuthStatus>;
  biliQrLogin: BiliQrLoginState;
  biliSmsPrepare: Ref<BiliSmsPrepare | null>;
  biliSmsForm: BiliSmsFormState;
  hardwareAccelOptions: Ref<HardwareAccelOption[]>;
  gpuInfos: Ref<GpuInfoLike[]>;
  actionMessage: Ref<string>;
}

/** 管理下载页中的认证状态、登录流程和硬件加速推荐。 */
export function useDownloaderAuth(options: UseDownloaderAuthOptions) {
  const {
    settings,
    biliAuthStatus,
    youtubeAuthStatus,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    hardwareAccelOptions,
    gpuInfos,
    actionMessage
  } = options;

  let biliQrPollTimer: number | null = null;
  let biliAuthRefreshSeq = 0;
  let biliSmsSendSeq = 0;
  let youtubeAuthRefreshSeq = 0;

  /** 使所有进行中的 B 站登录状态刷新请求失效，防止过期响应覆盖最新退出/切换状态。 */
  function invalidatePendingBiliAuthRefresh() {
    biliAuthRefreshSeq += 1;
  }

  /** 使所有进行中的 YouTube 登录状态刷新请求失效，防止过期响应覆盖最新清除/退出状态。 */
  function invalidatePendingYoutubeAuthRefresh() {
    youtubeAuthRefreshSeq += 1;
  }

  /** 停止当前 B 站二维码登录轮询。 */
  function stopBiliQrPolling() {
    if (biliQrPollTimer !== null) {
      window.clearInterval(biliQrPollTimer);
      biliQrPollTimer = null;
    }
    biliQrLogin.polling = false;
  }

  /** 刷新当前 B 站登录状态。 */
  async function refreshBiliAuthStatus() {
    const requestSeq = ++biliAuthRefreshSeq;
    try {
      const nextStatus = await refreshBiliAuthStatusCommand();
      if (requestSeq !== biliAuthRefreshSeq) return;
      biliAuthStatus.value = nextStatus;
    } catch (error) {
      if (requestSeq !== biliAuthRefreshSeq) return;
      biliAuthStatus.value = {
        loggedIn: false,
        source: "none",
        message: `读取 B 站登录状态失败: ${String(error)}`
      };
    }
  }

  async function loadCachedBiliAuthStatus() {
    const requestSeq = ++biliAuthRefreshSeq;
    try {
      const nextStatus = await getBiliAuthStatus();
      if (requestSeq !== biliAuthRefreshSeq) return;
      biliAuthStatus.value = nextStatus;
    } catch (error) {
      if (requestSeq !== biliAuthRefreshSeq) return;
      biliAuthStatus.value = {
        loggedIn: false,
        source: "none",
        message: `读取 B 站登录状态失败: ${String(error)}`
      };
    }
  }

  async function importBiliBrowserCookies(browser: string, profile?: string) {
    const normalizedBrowser = browser.trim();
    if (!normalizedBrowser) {
      actionMessage.value = "请选择需要提取 B 站 Cookie 的浏览器";
      throw new Error("请选择需要提取 B 站 Cookie 的浏览器");
    }

    try {
      const auth = await getBiliBrowserAuthStatus({
        browser: normalizedBrowser,
        profile: profile?.trim() || undefined
      });
      if (auth.loggedIn) {
        invalidatePendingBiliAuthRefresh();
        biliAuthStatus.value = auth;
        settings.biliCookieMode = "browser";
        settings.biliCookiesFile = await getBiliCookieFilePath();
        settings.biliCookiesFromBrowser = normalizedBrowser;
        settings.biliCookiesFromBrowserProfile = profile?.trim() || "";
        actionMessage.value = `已从 ${normalizedBrowser} 导入 B 站 Cookie`;
      } else {
        if (!biliAuthStatus.value.loggedIn) {
          biliAuthStatus.value = auth;
        }
        actionMessage.value = `从 ${normalizedBrowser} 读取到了 Cookie，但未识别到有效 B 站登录态，已保留原登录状态: ${auth.message ?? "请先在浏览器中登录 B 站"}`;
      }
      return auth;
    } catch (error) {
      actionMessage.value = `从浏览器提取 B 站 Cookie 失败: ${String(error)}`;
      throw error;
    }
  }

  async function pickBiliCookiesFile() {
    try {
      const selected = await chooseBiliCookiesFileCommand();
      if (!selected) {
        actionMessage.value = "已取消选择 B站 cookies.txt";
        return;
      }
      settings.biliCookieMode = "file";
      settings.biliCookiesFile = selected;
      settings.biliCookiesFromBrowser = "";
      settings.biliCookiesFromBrowserProfile = "";
      await refreshBiliAuthStatus();
      actionMessage.value = biliAuthStatus.value.loggedIn
          ? `已导入 B站 cookies.txt: ${selected}`
          : `已导入 B站 cookies.txt，但当前登录已失效或 Cookie 已过期: ${biliAuthStatus.value.message ?? "未识别到有效登录态"}`;
    } catch (error) {
      actionMessage.value = `选择 B站 cookies.txt 失败: ${String(error)}`;
    }
  }

  async function importBiliCookiesFile(path: string) {
    const trimmedPath = path.trim();
    if (!trimmedPath) {
      actionMessage.value = "请选择 B站 cookies.txt";
      return;
    }

    try {
      const importedPath = (await importBiliCookiesFileCommand(trimmedPath)).trim();
      settings.biliCookieMode = "file";
      settings.biliCookiesFile = importedPath;
      settings.biliCookiesFromBrowser = "";
      settings.biliCookiesFromBrowserProfile = "";
      await refreshBiliAuthStatus();
      actionMessage.value = biliAuthStatus.value.loggedIn
          ? `已导入 B站 cookies.txt: ${importedPath}`
          : `已导入 B站 cookies.txt，但当前登录已失效或 Cookie 已过期: ${biliAuthStatus.value.message ?? "未识别到有效登录态"}`;
    } catch (error) {
      actionMessage.value = `导入 B站 cookies.txt 失败: ${String(error)}`;
    }
  }

  /** 按当前 Cookie 和代理配置刷新 YouTube 登录状态。 */
  async function refreshYoutubeAuthStatus(allowAutoWebviewResync = true) {
    const requestSeq = ++youtubeAuthRefreshSeq;
    try {
      const activeProxy = resolveActiveProxySettings(settings);
      let resolvedProxyMode = activeProxy.proxyMode === "https" ? "http" : activeProxy.proxyMode;
      let resolvedProxyAddress = activeProxy.proxyAddress;
      let resolvedProxyPort = activeProxy.proxyPort;
      if (settings.proxyMode === "system") {
        try {
          const endpoint = await getSystemProxyEndpoint("http");
          resolvedProxyMode = "http";
          resolvedProxyAddress = endpoint.address;
          resolvedProxyPort = endpoint.port;
        } catch {
          resolvedProxyMode = "system";
        }
      }
      if (requestSeq !== youtubeAuthRefreshSeq) return;

      const resolveAuthStatusForPath = async (path: string) =>
        getYoutubeCookieFileAuthStatus({
          path,
          proxyMode: resolvedProxyMode,
          proxyAddress: resolvedProxyAddress,
          proxyPort: resolvedProxyPort,
          proxyUsername: activeProxy.proxyUsername,
          proxyPassword: activeProxy.proxyPassword
        });

      const defaultPath = (await getYoutubeCookieFilePath()).trim();
      const webviewPath = (await getYoutubeWebviewCookieFilePath()).trim();
      if (requestSeq !== youtubeAuthRefreshSeq) return;
      if (!defaultPath && !webviewPath) {
        youtubeAuthStatus.value = {
          loggedIn: false,
          source: "none",
          message: "请先配置本地 YouTube cookies.txt 文件"
        };
        return;
      }

      // Both paths are always returned by the backend, even when their files do
      // not exist. Preserve the currently selected WebView path instead of
      // unconditionally replacing it with the default path; otherwise an
      // expired WebView cookie file never reaches the resync branch below.
      const selectedPath = webviewPath
        && normalizePath(settings.youtubeCookiesFile) === normalizePath(webviewPath)
        ? webviewPath
        : defaultPath;
      if (!selectedPath) {
        throw new Error("cookies.txt 路径不能为空");
      }
      const nextStatus = await resolveAuthStatusForPath(selectedPath);
      if (requestSeq !== youtubeAuthRefreshSeq) return;
      settings.youtubeCookiesFile = selectedPath;
      youtubeAuthStatus.value = nextStatus;
      if (allowAutoWebviewResync
        && webviewPath
        && normalizePath(selectedPath) === normalizePath(webviewPath)
        && shouldAutoResyncYoutubeWebviewAuth(youtubeAuthStatus.value)) {
        try {
          const importedPath = (await syncYoutubeWebviewCookiesCommand()).trim() || webviewPath;
          if (requestSeq !== youtubeAuthRefreshSeq) return;
          if (importedPath) {
            const resyncedStatus = await resolveAuthStatusForPath(importedPath);
            if (requestSeq !== youtubeAuthRefreshSeq) return;
            settings.youtubeCookiesFile = importedPath;
            youtubeAuthStatus.value = resyncedStatus;
          }
        } catch (_) {
          // Keep the current invalid auth status when silent resync fails.
        }
      }
    } catch (error) {
      if (requestSeq !== youtubeAuthRefreshSeq) return;
      const message = String(error);
      if (message.includes("cookies.txt 文件不存在")) {
        youtubeAuthStatus.value = {
          loggedIn: false,
          source: "none",
          message: "当前 YouTube cookies.txt 文件不存在"
        };
        return;
      }

      youtubeAuthStatus.value = {
        loggedIn: false,
        source: "file",
        message: `读取 YouTube Cookie 状态失败: ${message}`
      };
    }
  }

  let biliQrLoginSeq = 0;
  let biliQrPollInFlight = false;

  /** 启动 B 站二维码登录并开始轮询确认结果。 */
  async function startBiliQrLogin() {
    const seq = ++biliQrLoginSeq;
    stopBiliQrPolling();
    biliQrPollInFlight = false;
    biliQrLogin.loading = true;
    biliQrLogin.message = "";
    biliQrLogin.status = "";

    try {
      const payload = await startBiliQrLoginCommand();
      if (seq !== biliQrLoginSeq) {
        return;
      }
      stopBiliQrPolling();
      biliQrLogin.qrcodeKey = payload.qrcodeKey;
      biliQrLogin.url = payload.url;
      biliQrLogin.status = "pending";
      biliQrLogin.message = "请使用哔哩哔哩 App 扫码登录";
      biliQrLogin.polling = true;

      biliQrPollTimer = window.setInterval(async () => {
        if (seq !== biliQrLoginSeq || biliQrPollInFlight || !biliQrLogin.qrcodeKey) return;
        biliQrPollInFlight = true;

        try {
          const result = await pollBiliQrLogin(biliQrLogin.qrcodeKey);
          if (seq !== biliQrLoginSeq) return;
          biliQrLogin.status = result.status;
          biliQrLogin.message = result.message;

          if (result.status === "confirmed" && result.auth) {
            invalidatePendingBiliAuthRefresh();
            biliAuthStatus.value = result.auth;
            settings.biliCookiesFromBrowser = "";
            settings.biliCookiesFromBrowserProfile = "";
            try {
              settings.biliCookiesFile = await getBiliCookieFilePath();
            } catch {
              // Ignore path lookup errors after successful QR login.
            }
            stopBiliQrPolling();
          } else if (result.status === "expired") {
            stopBiliQrPolling();
          }
        } catch (error) {
          if (seq !== biliQrLoginSeq) return;
          biliQrLogin.message = String(error);
          stopBiliQrPolling();
        } finally {
          biliQrPollInFlight = false;
        }
      }, 2000);
    } catch (error) {
      if (seq !== biliQrLoginSeq) return;
      biliQrLogin.message = String(error);
    } finally {
      if (seq === biliQrLoginSeq) {
        biliQrLogin.loading = false;
      }
    }
  }

  /** 取消当前 B 站二维码登录流程。 */
  function cancelBiliQrLogin() {
    biliQrLoginSeq += 1;
    biliQrPollInFlight = false;
    stopBiliQrPolling();
    biliQrLogin.qrcodeKey = "";
    biliQrLogin.url = "";
    biliQrLogin.status = "";
    biliQrLogin.message = "";
  }

  /** 获取 B 站短信登录所需的前置验证参数。 */
  async function prepareBiliSmsLogin(options?: { preserveCode?: boolean; silentMessage?: boolean }) {
    try {
      const payload = await prepareBiliSmsLoginCommand();
      biliSmsPrepare.value = payload;
      biliSmsForm.token = payload.token;
      biliSmsForm.challenge = payload.challenge;
      biliSmsForm.validate = "";
      biliSmsForm.seccode = "";
      if (!options?.preserveCode) {
        biliSmsForm.captchaKey = "";
        biliSmsForm.code = "";
      }
      if (!options?.silentMessage) {
        biliSmsForm.message = "已获取短信登录前置验证参数，请先完成人机验证。";
      }
    } catch (error) {
      biliSmsForm.message = String(error);
    }
  }

  /** 更新短信登录表单中的指定字段。 */
  function updateBiliSmsField(field: string, value: string) {
    if (field in biliSmsForm) {
      (biliSmsForm as unknown as Record<string, string>)[field] = value;
    }
  }

  let biliSmsCooldownTimer: number | null = null;

  function stopBiliSmsCooldown() {
    if (biliSmsCooldownTimer !== null) {
      window.clearInterval(biliSmsCooldownTimer);
      biliSmsCooldownTimer = null;
    }
    biliSmsForm.cooldownSeconds = 0;
  }

  function startBiliSmsCooldown(seconds = 60) {
    stopBiliSmsCooldown();
    biliSmsForm.cooldownSeconds = seconds;
    biliSmsCooldownTimer = window.setInterval(() => {
      const next = (biliSmsForm.cooldownSeconds ?? 0) - 1;
      if (next <= 0) {
        stopBiliSmsCooldown();
        // 倒计时结束后自动刷新一次性极验参数（保留已填验证码与 captchaKey），方便直接重发。
        void prepareBiliSmsLogin({ preserveCode: true, silentMessage: true });
      } else {
        biliSmsForm.cooldownSeconds = next;
      }
    }, 1000);
  }

  /** 发送 B 站短信登录验证码。 */
  async function sendBiliSmsCode() {
    if (biliSmsForm.sending || (biliSmsForm.cooldownSeconds ?? 0) > 0) {
      return;
    }
    const phone = biliSmsForm.phone.trim();
    if (!phone) {
      biliSmsForm.message = "请输入手机号。";
      return;
    }
    if (!biliSmsForm.validate.trim() || !biliSmsForm.seccode.trim()) {
      biliSmsForm.message = "请先完成人机验证后再获取验证码。";
      return;
    }

    biliSmsForm.sending = true;
    biliSmsForm.message = "";
    const smsSendSeq = biliSmsSendSeq;

    try {
      const normalizedCountryCode = biliSmsForm.countryCode.trim().replace(/^\+/, "") || "86";
      const result = await sendBiliSmsCodeCommand({
        phone,
        countryCode: normalizedCountryCode,
        token: biliSmsForm.token,
        challenge: biliSmsForm.challenge,
        validate: biliSmsForm.validate,
        seccode: biliSmsForm.seccode
      });
      if (smsSendSeq !== biliSmsSendSeq) {
        return;
      }
      biliSmsForm.captchaKey = result.captchaKey;
      biliSmsForm.validate = "";
      biliSmsForm.seccode = "";
      biliSmsForm.message = result.message;
      startBiliSmsCooldown(60);
    } catch (error) {
      if (smsSendSeq !== biliSmsSendSeq) {
        return;
      }
      const errorMessage = String(error);
      // 极验凭证为一次性使用，失败后自动刷新极验参数，避免重复提交已失效凭证。
      biliSmsForm.validate = "";
      biliSmsForm.seccode = "";
      await prepareBiliSmsLogin({ preserveCode: true, silentMessage: true });
      if (smsSendSeq !== biliSmsSendSeq) {
        return;
      }
      biliSmsForm.message = errorMessage;
    } finally {
      biliSmsForm.sending = false;
    }
  }

  /** 使用短信验证码完成 B 站登录。 */
  async function loginBiliWithSms() {
    if (biliSmsForm.submitting) {
      return;
    }
    const phone = biliSmsForm.phone.trim();
    const code = biliSmsForm.code.trim();
    if (!phone) {
      biliSmsForm.message = "请输入手机号。";
      return;
    }
    if (!biliSmsForm.captchaKey.trim()) {
      biliSmsForm.message = "请先发送短信验证码。";
      return;
    }
    if (!code) {
      biliSmsForm.message = "请输入短信验证码。";
      return;
    }

    biliSmsForm.submitting = true;
    biliSmsForm.message = "";

    try {
      const normalizedCountryCode = biliSmsForm.countryCode.trim().replace(/^\+/, "") || "86";
      const auth = await loginBiliWithSmsCommand({
        phone,
        countryCode: normalizedCountryCode,
        code,
        captchaKey: biliSmsForm.captchaKey
      });
      invalidatePendingBiliAuthRefresh();
      biliAuthStatus.value = auth;
      settings.biliCookiesFromBrowser = "";
      settings.biliCookiesFromBrowserProfile = "";
      try {
        settings.biliCookiesFile = await getBiliCookieFilePath();
      } catch {
        // Ignore path lookup errors after successful login.
      }
      stopBiliSmsCooldown();
      biliSmsForm.message = "短信登录成功。";
    } catch (error) {
      biliSmsForm.message = String(error);
    } finally {
      biliSmsForm.submitting = false;
    }
  }

  /** 退出当前 B 站登录并清理前端状态。 */
  async function logoutBiliAuth() {
    invalidatePendingBiliAuthRefresh();
    biliSmsSendSeq += 1;
    stopBiliSmsCooldown();
    settings.biliCookieMode = "browser";
    settings.biliCookiesFile = "";
    settings.biliCookiesFromBrowser = "";
    settings.biliCookiesFromBrowserProfile = "";
    biliAuthStatus.value = {
      loggedIn: false,
      source: "none",
      message: "当前未登录 B 站账号"
    };
    cancelBiliQrLogin();
    biliSmsPrepare.value = null;
    biliSmsForm.captchaKey = "";
    biliSmsForm.code = "";
    biliSmsForm.message = "";
    try {
      await logoutBiliAuthCommand();
    } catch (error) {
      actionMessage.value = `退出 B 站登录失败: ${String(error)}`;
    }
  }

  /** 根据显卡信息为当前环境推荐硬件加速模式。 */
  function recommendHardwareAccel() {
    return recommendHardwareAccelMode(gpuInfos.value, hardwareAccelOptions.value);
  }

  /** 清理认证模块内部的轮询资源。 */
  function cleanupAuth() {
    stopBiliQrPolling();
    stopBiliSmsCooldown();
  }

  return {
    refreshBiliAuthStatus,
    loadCachedBiliAuthStatus,
    importBiliBrowserCookies,
    pickBiliCookiesFile,
    importBiliCookiesFile,
    refreshYoutubeAuthStatus,
    invalidatePendingYoutubeAuthRefresh,
    startBiliQrLogin,
    cancelBiliQrLogin,
    prepareBiliSmsLogin,
    updateBiliSmsField,
    sendBiliSmsCode,
    loginBiliWithSms,
    logoutBiliAuth,
    recommendHardwareAccel,
    cleanupAuth
  };
}
