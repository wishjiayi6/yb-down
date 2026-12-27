import test from "node:test";
import assert from "node:assert/strict";
import { ref } from "vue";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { useDownloaderAuth } from "../../src/features/downloader/composables/useDownloaderAuth";
import { useClipboardMonitor } from "../../src/features/downloader/composables/useClipboardMonitor";
import { markInternalClipboardCopy } from "../../src/shared/clipboardHistory";
import type {
  BiliAuthStatus,
  BiliSmsPrepare,
  HardwareAccelOption,
  YoutubeAuthStatus
} from "../../src/features/downloader/types";

function withMockWindow(run: () => Promise<void>) {
  const g = globalThis as Record<string, unknown>;
  const hadWindow = Object.prototype.hasOwnProperty.call(g, "window");
  const prevWindow = g.window;
  const hadCrypto = Object.prototype.hasOwnProperty.call(g, "crypto");
  const storage = new Map<string, string>();
  const mockLocalStorage = {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, val: string) => {
      storage.set(key, val);
    },
    removeItem: (key: string) => {
      storage.delete(key);
    },
    clear: () => storage.clear()
  };
  g.window = g;
  g.localStorage = mockLocalStorage;
  if (!hadCrypto) {
    g.crypto = {
      getRandomValues<T extends ArrayBufferView>(arr: T): T {
        const view = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
        for (let i = 0; i < view.length; i += 1) {
          view[i] = (i * 31 + 7) & 0xff;
        }
        return arr;
      }
    };
  }
  return run().finally(() => {
    clearMocks();
    if (hadWindow) {
      g.window = prevWindow;
    } else {
      delete g.window;
    }
  });
}

function createAuthHarness() {
  const settings = {
    biliCookieMode: "file" as "browser" | "file",
    biliCookiesFromBrowser: "chrome",
    biliCookiesFromBrowserProfile: "",
    biliCookiesFile: "/tmp/bili.txt",
    youtubeCookiesFile: "/tmp/yt.txt",
    proxyMode: "none" as const,
    httpsProxyAddress: "",
    httpsProxyPort: "",
    httpsProxyUsername: "",
    httpsProxyPassword: "",
    socketProxyAddress: "",
    socketProxyPort: "",
    socketProxyUsername: "",
    socketProxyPassword: ""
  };
  const biliAuthStatus = ref<BiliAuthStatus>({
    loggedIn: false,
    source: "none",
    message: "未登录"
  });
  const youtubeAuthStatus = ref<YoutubeAuthStatus>({
    loggedIn: false,
    source: "none",
    message: "未登录"
  });
  const biliQrLogin = {
    loading: false,
    polling: false,
    qrcodeKey: "",
    url: "",
    status: "idle",
    message: ""
  };
  const biliSmsPrepare = ref<BiliSmsPrepare | null>(null);
  const biliSmsForm = {
    countryCode: "86",
    phone: "",
    challenge: "",
    validate: "",
    seccode: "",
    token: "",
    code: "",
    captchaKey: "",
    sending: false,
    submitting: false,
    cooldownSeconds: 0,
    message: ""
  };
  const hardwareAccelOptions = ref<HardwareAccelOption[]>([{ value: "disabled", label: "禁用" }]);
  const gpuInfos = ref<Array<{ name: string; videoProcessor?: string }>>([]);
  const actionMessage = ref("");

  const auth = useDownloaderAuth({
    settings,
    biliAuthStatus,
    youtubeAuthStatus,
    biliQrLogin,
    biliSmsPrepare,
    biliSmsForm,
    hardwareAccelOptions,
    gpuInfos,
    actionMessage
  });

  return { auth, settings, biliAuthStatus, youtubeAuthStatus, biliQrLogin, biliSmsForm, actionMessage };
}

test("useDownloaderAuth: Bili auth refresh guard, QR flow, SMS validation, and logout cleanup", async () => {
  await withMockWindow(async () => {
    let refreshCall = 0;
    let resolveFirstRefresh!: (status: BiliAuthStatus) => void;

    mockIPC((cmd) => {
      switch (cmd) {
        case "get_bili_auth_status":
          return { loggedIn: true, source: "file", username: "CachedUP", message: "已登录" };
        case "refresh_bili_auth_status":
          refreshCall += 1;
          if (refreshCall === 1) {
            return new Promise<BiliAuthStatus>((resolve) => {
              resolveFirstRefresh = resolve;
            });
          }
          return { loggedIn: true, source: "qr", username: "FreshUP", message: "已登录" };
        case "start_bili_qr_login":
          return { qrcodeKey: "qr-key-1", url: "https://passport.bilibili.com/qr?k=1" };
        case "poll_bili_qr_login":
          return { status: "expired", message: "二维码已过期" };
        case "logout_bili_auth":
          return { loggedIn: false, source: "none", message: "已退出登录" };
        case "get_youtube_cookie_file_auth_status":
          return { loggedIn: true, source: "file", username: "YTUser", message: "已登录" };
        case "get_youtube_cookie_file_path_command":
          return "/tmp/yt.txt";
        case "get_youtube_webview_cookie_file_path_command":
          return "/tmp/yt-webview.txt";
        case "get_bili_cookie_file_path":
          return "/tmp/bili.txt";
        default:
          return null;
      }
    });

    const h = createAuthHarness();
    try {
      await h.auth.loadCachedBiliAuthStatus();
      assert.equal(h.biliAuthStatus.value.loggedIn, true);
      assert.equal(h.biliAuthStatus.value.username, "CachedUP");

      // Sequence guard: stale first refresh must not overwrite newer second refresh
      const p1 = h.auth.refreshBiliAuthStatus();
      const p2 = h.auth.refreshBiliAuthStatus();
      await p2;
      resolveFirstRefresh({ loggedIn: false, source: "none", message: "stale" });
      await p1;
      assert.equal(h.biliAuthStatus.value.loggedIn, true);
      assert.equal(h.biliAuthStatus.value.username, "FreshUP");

      // Start QR login and cancel cleans up polling state
      await h.auth.startBiliQrLogin();
      assert.equal(h.biliQrLogin.qrcodeKey, "qr-key-1");
      h.auth.cancelBiliQrLogin();
      assert.equal(h.biliQrLogin.polling, false);

      // SMS send validates empty phone without IPC error
      await h.auth.sendBiliSmsCode();
      assert.ok(h.biliSmsForm.message.length > 0);

      // YouTube auth refresh reads cookie file auth status
      await h.auth.refreshYoutubeAuthStatus();
      assert.equal(h.youtubeAuthStatus.value.loggedIn, true);
      assert.equal(h.youtubeAuthStatus.value.username, "YTUser");

      // Logout clears auth status
      await h.auth.logoutBiliAuth();
      assert.equal(h.biliAuthStatus.value.loggedIn, false);
    } finally {
      h.auth.cleanupAuth();
    }
  });
});

test("useDownloaderAuth: sendBiliSmsCode preserves captchaKey across concurrent auth refresh", async () => {
  await withMockWindow(async () => {
    let resolveSms!: (value: { captchaKey: string }) => void;
    mockIPC((cmd) => {
      if (cmd === "send_bili_sms_code") {
        return new Promise((resolve) => {
          resolveSms = resolve as (value: { captchaKey: string }) => void;
        });
      }
      if (cmd === "get_bili_auth_status") {
        return { loggedIn: false, source: "none", message: "未登录" };
      }
      if (cmd === "logout_bili_auth") {
        return null;
      }
      return null;
    });

    const h = createAuthHarness();
    try {
      h.biliSmsForm.phone = "13800138000";
      h.biliSmsForm.token = "tok";
      h.biliSmsForm.challenge = "chal";
      h.biliSmsForm.validate = "val";
      h.biliSmsForm.seccode = "sec";

      const smsPromise = h.auth.sendBiliSmsCode();
      // Background auth status refresh during in-flight SMS send must NOT discard captchaKey
      await h.auth.refreshBiliAuthStatus();
      resolveSms({ captchaKey: "cap-key-valid" });
      await smsPromise;

      assert.equal(h.biliSmsForm.captchaKey, "cap-key-valid");
      assert.ok((h.biliSmsForm.cooldownSeconds ?? 0) > 0);
    } finally {
      h.auth.cleanupAuth();
    }
  });
});

test("useClipboardMonitor: event-driven detection, dedup, internal copy suppression, and cleanup", async () => {
  await withMockWindow(async () => {
    mockIPC(() => null, { shouldMockEvents: true });

    const detected: string[] = [];
    const errors: string[] = [];
    const monitor = useClipboardMonitor({
      readClipboardText: async () => "",
      extractSupportedClipboardUrl: (text) =>
        text.includes("bilibili.com/video/") ? text.trim() : null,
      getClipboardRecordMode: () => "all",
      onDetectedUrl: (url) => {
        detected.push(url);
      },
      onReadError: (msg) => errors.push(msg)
    });

    try {
      await monitor.setAutoClipboardParsingEnabled(true);
      await monitor.syncClipboardMonitoring();

      const targetUrl = "https://www.bilibili.com/video/BV1clipTest1";
      await emit("clipboard://changed", targetUrl);
      await new Promise((resolve) => setTimeout(resolve, 20));
      assert.deepEqual(detected, [targetUrl]);

      // Duplicate emission is ignored
      await emit("clipboard://changed", targetUrl);
      await new Promise((resolve) => setTimeout(resolve, 20));
      assert.deepEqual(detected, [targetUrl]);

      // Internal copy is suppressed (both auto-parse and clipboard history)
      const internalUrl = "https://www.bilibili.com/video/BV1internal1";
      markInternalClipboardCopy(internalUrl);
      await emit("clipboard://changed", internalUrl);
      await new Promise((resolve) => setTimeout(resolve, 20));
      assert.deepEqual(detected, [targetUrl]);
      const historyMod = await import("../../src/shared/clipboardHistory");
      assert.equal(
        historyMod.listClipboardHistory().some((item) => item.text === internalUrl),
        false
      );
      assert.equal(errors.length, 0);
    } finally {
      monitor.stopClipboardMonitoring();
    }
  });
});
