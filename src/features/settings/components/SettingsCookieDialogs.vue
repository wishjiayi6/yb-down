<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { isMacOS } from "../../../shared/platform";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import chromeBrowserLogo from "../../../assets/browser/chrome.ico";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import {
  forceCloseChromeProcesses,
  isChromeProcessRunning,
  restartChromeWithRestore
} from "../../../shared/tauri/tools";
import { pickSettingsContextBindings, useSettingsPageContext } from "../context/settingsPageContext";
import { youtubeCookieBrowserOptions } from "./settingsPageOptions";

const props = useSettingsPageContext();
const {
  biliCookiesFile,
  onPickBiliCookiesFile,
  onPickYoutubeCookiesFile,
  onUpdateBiliCookiesFile,
  onUpdateYoutubeCookiesFile,
  youtubeCookiesFile
} = pickSettingsContextBindings(props, [
  "biliCookiesFile",
  "onPickBiliCookiesFile",
  "onPickYoutubeCookiesFile",
  "onUpdateBiliCookiesFile",
  "onUpdateYoutubeCookiesFile",
  "youtubeCookiesFile"
]);

const BROWSER_DISPLAY_NAMES: Record<string, string> = {
  chrome: "Google Chrome",
  edge: "Microsoft Edge",
  firefox: "Firefox"
};

const browserDisplayOptions = computed(() =>
  youtubeCookieBrowserOptions.map((item) => ({
    value: item.value,
    label: BROWSER_DISPLAY_NAMES[item.value.toLowerCase()] || item.label,
    icon: item.icon
  }))
);

function getBrowserDisplayOption(value: string) {
  return (
    browserDisplayOptions.value.find((item) => item.value === value)
    ?? browserDisplayOptions.value[0]
  );
}

function getBrowserDisplayName(value: string) {
  return BROWSER_DISPLAY_NAMES[value.toLowerCase()] || value;
}

function extractFileName(filePath: string): string {
  const trimmed = filePath.trim();
  if (!trimmed) return "";
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || trimmed;
}

const biliCookieDialogOpen = ref(false);
const youtubeCookieDialogOpen = ref(false);
const biliCookieMode = ref<"browser" | "file">("browser");
const biliCookieBrowser = ref("chrome");
const biliCookieApplying = ref(false);
const biliCookieRefreshing = ref(false);
const biliCookieFeedback = ref("");
const biliBrowserMenuOpen = ref(false);

const youtubeCookieMode = ref<"browser" | "file">("browser");
const youtubeCookieBrowser = ref("chrome");
const youtubeCookieBrowserProfile = ref("");
const youtubeCookieApplying = ref(false);
const youtubeCookieRefreshing = ref(false);
const youtubeCookieFeedback = ref("");
const youtubeBrowserMenuOpen = ref(false);

const chromeCookieConfirmOpen = ref(false);
const chromeCookieConfirmLoading = ref(false);
const chromeCookieConfirmTarget = ref<"bili" | "youtube" | null>(null);
const chromeCookieConfirmMessage = ref("");

const biliCookieDialogRef = ref<HTMLElement | null>(null);
const youtubeCookieDialogRef = ref<HTMLElement | null>(null);
const biliCookieDialogPosition = ref({ x: 0, y: 0 });
const youtubeCookieDialogPosition = ref({ x: 0, y: 0 });
const biliCookieDialogDragging = ref(false);
const youtubeCookieDialogDragging = ref(false);

type LocalDialogKey = "bili-cookie" | "youtube-cookie";
let activeDrag: { key: LocalDialogKey; pointerId: number; offsetX: number; offsetY: number } | null = null;

function getDialogEl(key: LocalDialogKey) {
  return key === "bili-cookie" ? biliCookieDialogRef.value : youtubeCookieDialogRef.value;
}

function getDialogPos(key: LocalDialogKey) {
  return key === "bili-cookie" ? biliCookieDialogPosition : youtubeCookieDialogPosition;
}

function setDialogDragging(key: LocalDialogKey, dragging: boolean) {
  if (key === "bili-cookie") {
    biliCookieDialogDragging.value = dragging;
  } else {
    youtubeCookieDialogDragging.value = dragging;
  }
}

function clampPos(key: LocalDialogKey, nextX: number, nextY: number) {
  const el = getDialogEl(key);
  const w = el?.offsetWidth ?? 432;
  const h = el?.offsetHeight ?? 420;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}

async function centerDialog(key: LocalDialogKey) {
  await nextTick();
  const el = getDialogEl(key);
  if (!el) return;
  getDialogPos(key).value = clampPos(
    key,
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}

function stopDraggingForKey(key: LocalDialogKey) {
  if (activeDrag?.key !== key) return;
  activeDrag = null;
  setDialogDragging(key, false);
}

function handleDialogDragStart(key: LocalDialogKey, event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest("button, input, select, textarea, a")) return;
  const pos = getDialogPos(key).value;
  activeDrag = {
    key,
    pointerId: event.pointerId,
    offsetX: event.clientX - pos.x,
    offsetY: event.clientY - pos.y
  };
  setDialogDragging(key, true);
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
}

function handleDialogPointerMove(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  getDialogPos(activeDrag.key).value = clampPos(
    activeDrag.key,
    event.clientX - activeDrag.offsetX,
    event.clientY - activeDrag.offsetY
  );
}

function handleDialogPointerUp(event: PointerEvent) {
  if (!activeDrag || activeDrag.pointerId !== event.pointerId) return;
  stopDraggingForKey(activeDrag.key);
}

function handleWindowResize() {
  if (biliCookieDialogOpen.value) {
    biliCookieDialogPosition.value = clampPos("bili-cookie", biliCookieDialogPosition.value.x, biliCookieDialogPosition.value.y);
  }
  if (youtubeCookieDialogOpen.value) {
    youtubeCookieDialogPosition.value = clampPos("youtube-cookie", youtubeCookieDialogPosition.value.x, youtubeCookieDialogPosition.value.y);
  }
}

function handleGlobalClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  if (biliBrowserMenuOpen.value && !target?.closest(".cookie-import-select-wrap")) {
    biliBrowserMenuOpen.value = false;
  }
  if (youtubeBrowserMenuOpen.value && !target?.closest(".cookie-import-select-wrap")) {
    youtubeBrowserMenuOpen.value = false;
  }
}

function handleGlobalKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    if (biliBrowserMenuOpen.value || youtubeBrowserMenuOpen.value) {
      biliBrowserMenuOpen.value = false;
      youtubeBrowserMenuOpen.value = false;
      return;
    }
    if (chromeCookieConfirmOpen.value) {
      closeChromeCookieConfirm();
      return;
    }
    if (biliCookieDialogOpen.value) {
      closeBiliCookieDialog();
      return;
    }
    if (youtubeCookieDialogOpen.value) {
      closeYoutubeCookieDialog();
    }
  }
}

onMounted(() => {
  window.addEventListener("resize", handleWindowResize);
  window.addEventListener("click", handleGlobalClick);
  window.addEventListener("keydown", handleGlobalKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", handleWindowResize);
  window.removeEventListener("click", handleGlobalClick);
  window.removeEventListener("keydown", handleGlobalKeydown);
});

watch(
  () => props.biliCookieMode,
  (value) => {
    biliCookieMode.value = value;
  },
  { immediate: true }
);

watch(
  () => props.biliCookiesFromBrowser,
  (value) => {
    biliCookieBrowser.value = value || "chrome";
  },
  { immediate: true }
);

watch(
  () => props.biliAuthStatus.loggedIn,
  (loggedIn) => {
    if (!loggedIn) {
      biliCookieFeedback.value = "";
    }
  }
);

watch(
  () => props.youtubeCookieMode,
  (value) => {
    youtubeCookieMode.value = value;
  },
  { immediate: true }
);

watch(
  () => props.youtubeCookiesFromBrowser,
  (value) => {
    youtubeCookieBrowser.value = value || "chrome";
  },
  { immediate: true }
);

watch(
  () => props.youtubeCookiesFromBrowserProfile,
  (value) => {
    youtubeCookieBrowserProfile.value = value;
  },
  { immediate: true }
);

function selectBiliBrowser(value: string) {
  biliCookieBrowser.value = value;
  biliBrowserMenuOpen.value = false;
}

function selectYoutubeBrowser(value: string) {
  youtubeCookieBrowser.value = value;
  youtubeBrowserMenuOpen.value = false;
}

function resolveParentDirectory(path: string): string {
  const normalized = path.trim().replace(/[\\/]+$/, "");
  if (!normalized) return "";
  const lastSeparatorIndex = Math.max(normalized.lastIndexOf("/"), normalized.lastIndexOf("\\"));
  if (lastSeparatorIndex <= 0) {
    return "";
  }
  return normalized.slice(0, lastSeparatorIndex);
}

function handleOpenBiliCookieLocation() {
  const directory = resolveParentDirectory(props.biliCookiesFile);
  if (!directory) return;
  void props.onOpenOutputDir(directory);
}

function handleOpenYoutubeCookieLocation() {
  const directory = resolveParentDirectory(props.youtubeCookiesFile);
  if (!directory) return;
  void props.onOpenOutputDir(directory);
}

function clearBiliCookieFeedback() {
  biliCookieFeedback.value = "";
}

function clearYoutubeCookieFeedback() {
  youtubeCookieFeedback.value = "";
}

async function handleRefreshBiliAuthStatus() {
  if (biliCookieRefreshing.value) return;
  biliCookieRefreshing.value = true;
  biliCookieFeedback.value = "";
  try {
    await Promise.resolve(props.onRefreshBiliAuthStatus());
  } finally {
    biliCookieRefreshing.value = false;
  }
}

async function handleRefreshYoutubeAuthStatus() {
  if (youtubeCookieRefreshing.value) return;
  youtubeCookieRefreshing.value = true;
  youtubeCookieFeedback.value = "";
  try {
    await Promise.resolve(props.onRefreshYoutubeAuthStatus());
  } finally {
    youtubeCookieRefreshing.value = false;
  }
}

function closeBiliCookieDialog() {
  biliBrowserMenuOpen.value = false;
  biliCookieFeedback.value = "";
  biliCookieDialogOpen.value = false;
  stopDraggingForKey("bili-cookie");
}

async function openBiliCookieDialog() {
  biliBrowserMenuOpen.value = false;
  biliCookieFeedback.value = "";
  biliCookieDialogOpen.value = true;
  await centerDialog("bili-cookie");
}

async function openYoutubeCookieDialog(options?: { resetToBrowser?: boolean }) {
  youtubeBrowserMenuOpen.value = false;
  if (options?.resetToBrowser) {
    youtubeCookieMode.value = "browser";
    youtubeCookieBrowser.value = props.youtubeCookiesFromBrowser || "chrome";
    youtubeCookieBrowserProfile.value = props.youtubeCookiesFromBrowserProfile;
  }
  youtubeCookieFeedback.value = "";
  youtubeCookieDialogOpen.value = true;
  await centerDialog("youtube-cookie");
}

function closeYoutubeCookieDialog() {
  youtubeBrowserMenuOpen.value = false;
  youtubeCookieFeedback.value = "";
  youtubeCookieDialogOpen.value = false;
  stopDraggingForKey("youtube-cookie");
}

async function shouldConfirmChromeCookieImport(mode: "browser" | "file", browser: string) {
  if (mode !== "browser" || browser.trim().toLowerCase() !== "chrome") {
    return false;
  }

  try {
    return await isChromeProcessRunning();
  } catch {
    return true;
  }
}

async function applyBiliCookieSource() {
  if (biliCookieApplying.value) {
    return;
  }

  if (await shouldConfirmChromeCookieImport(biliCookieMode.value, biliCookieBrowser.value)) {
    const chromeProcessLabel = isMacOS() ? "Google Chrome" : "chrome.exe";
    chromeCookieConfirmTarget.value = "bili";
    chromeCookieConfirmMessage.value = `检测到你选择了 Chrome。点击确定后会强制关闭 ${chromeProcessLabel} 及相关进程，然后再从 Chrome 自动导入 B 站 Cookie。点击取消将关闭弹窗，并且不执行导入。`;
    chromeCookieConfirmOpen.value = true;
    return;
  }

  await performBiliCookieSourceImport();
}

async function performBiliCookieSourceImport() {
  const browserLabel = getBrowserDisplayName(biliCookieBrowser.value);
  biliCookieApplying.value = true;
  biliCookieFeedback.value = biliCookieMode.value === "browser"
    ? `正在从 ${browserLabel} 获取 Cookie...`
    : "正在导入 B 站 cookies.txt...";
  try {
    if (biliCookieMode.value === "browser") {
      const auth = await props.onImportBiliBrowserCookies(biliCookieBrowser.value);
      biliCookieFeedback.value = auth?.loggedIn
        ? `已从 ${browserLabel} 导入 B 站 Cookie`
        : `从 ${browserLabel} 读取到了 Cookie，但未识别到有效 B 站登录态，请先在浏览器中登录 B 站`;
    } else {
      props.onUpdateBiliCookieMode("file");
      await props.onImportBiliCookiesFile(props.biliCookiesFile);
      biliCookieFeedback.value = "B 站 cookies.txt 导入已完成，请查看主界面状态提示";
    }
  } catch (error) {
    biliCookieFeedback.value = `Cookie 处理失败: ${String(error)}`;
  } finally {
    biliCookieApplying.value = false;
  }
}

async function applyYoutubeCookieSource() {
  if (youtubeCookieApplying.value) {
    return;
  }

  if (await shouldConfirmChromeCookieImport(youtubeCookieMode.value, youtubeCookieBrowser.value)) {
    const chromeProcessLabel = isMacOS() ? "Google Chrome" : "chrome.exe";
    chromeCookieConfirmTarget.value = "youtube";
    chromeCookieConfirmMessage.value = `检测到你选择了 Chrome。点击确定后会强制关闭 ${chromeProcessLabel} 及相关进程，然后再从 Chrome 自动导入 YouTube Cookie。点击取消将关闭弹窗，并且不执行导入。`;
    chromeCookieConfirmOpen.value = true;
    return;
  }

  await performYoutubeCookieSourceImport();
}

async function performYoutubeCookieSourceImport() {
  const browserProfile = youtubeCookieBrowserProfile.value.trim();
  const browserLabel = getBrowserDisplayName(youtubeCookieBrowser.value);
  props.onUpdateYoutubeCookiesFromBrowser(youtubeCookieBrowser.value);
  props.onUpdateYoutubeCookiesFromBrowserProfile(browserProfile);
  youtubeCookieApplying.value = true;
  youtubeCookieFeedback.value = youtubeCookieMode.value === "browser"
    ? `正在从 ${browserLabel} 导入 Cookie 到本地...`
    : "正在导入 YouTube cookies.txt 到本地...";
  try {
    if (youtubeCookieMode.value === "browser") {
      const importedPath = await props.onImportYoutubeBrowserCookies(youtubeCookieBrowser.value, browserProfile || undefined);
      youtubeCookieFeedback.value = importedPath
        ? `已从 ${browserLabel} 导入 Cookie 到本地`
        : `从 ${browserLabel} 导入的 Cookie 未通过登录态校验，请先在浏览器中登录 YouTube`;
    } else if (youtubeCookieMode.value === "file") {
      props.onUpdateYoutubeCookieMode("file");
      await props.onImportYoutubeCookiesFile(props.youtubeCookiesFile);
      youtubeCookieFeedback.value = "YouTube cookies.txt 已导入到本地，请查看主界面状态提示";
    }
  } catch (error) {
    youtubeCookieFeedback.value = `Cookie 处理失败: ${String(error)}`;
  } finally {
    youtubeCookieApplying.value = false;
  }
}

function closeChromeCookieConfirm() {
  if (chromeCookieConfirmLoading.value) {
    return;
  }
  chromeCookieConfirmOpen.value = false;
  chromeCookieConfirmTarget.value = null;
  chromeCookieConfirmMessage.value = "";
}

function appendChromeRestoreFeedback(target: "bili" | "youtube", message: string) {
  if (target === "bili") {
    biliCookieFeedback.value = biliCookieFeedback.value
      ? `${biliCookieFeedback.value}\n${message}`
      : message;
    return;
  }

  youtubeCookieFeedback.value = youtubeCookieFeedback.value
    ? `${youtubeCookieFeedback.value}\n${message}`
    : message;
}

async function confirmChromeCookieImport() {
  if (chromeCookieConfirmLoading.value || !chromeCookieConfirmTarget.value) {
    return;
  }

  chromeCookieConfirmLoading.value = true;
  const target = chromeCookieConfirmTarget.value;
  let chromeClosed = false;
  try {
    await forceCloseChromeProcesses();
    chromeClosed = true;
    chromeCookieConfirmOpen.value = false;

    if (target === "bili") {
      await performBiliCookieSourceImport();
    } else if (target === "youtube") {
      await performYoutubeCookieSourceImport();
    }
  } catch (error) {
    const message = `关闭 Chrome 失败: ${String(error)}`;
    if (target === "bili") {
      biliCookieFeedback.value = message;
    } else if (target === "youtube") {
      youtubeCookieFeedback.value = message;
    }
  } finally {
    if (chromeClosed) {
      try {
        await restartChromeWithRestore();
        appendChromeRestoreFeedback(target, "已重新启动 Chrome，并尝试恢复关闭前的窗口和标签页");
      } catch (error) {
        appendChromeRestoreFeedback(
          target,
          `Chrome Cookie 导入完成后重启浏览器失败: ${String(error)}`
        );
      }
    }
    chromeCookieConfirmLoading.value = false;
    chromeCookieConfirmTarget.value = null;
    chromeCookieConfirmMessage.value = "";
    chromeCookieConfirmOpen.value = false;
  }
}

type CookieStatusTone = "success" | "warning" | "error" | "loading";

function classifyCookieStatusTone(message: string, applying: boolean): CookieStatusTone {
  if (applying) return "loading";
  const normalized = message.trim();
  if (!normalized) return "warning";
  if (
    normalized.includes("已导入")
    || normalized.includes("已从")
    || normalized.includes("Cookie 可用")
    || normalized.includes("已登录")
    || normalized.includes("已识别账号")
    || normalized.includes("登录态已确认")
  ) {
    return "success";
  }
  if (
    normalized.includes("失败")
    || normalized.includes("不存在")
    || normalized.includes("冲突")
    || normalized.includes("已失效")
    || normalized.includes("未通过")
    || normalized.includes("未识别到有效")
  ) {
    return "error";
  }
  return "warning";
}

const biliCookieDisplayMessage = computed(() => {
  if (biliCookieApplying.value) {
    return biliCookieMode.value === "browser"
      ? `正在从 ${getBrowserDisplayName(biliCookieBrowser.value)} 获取 Cookie...`
      : "正在导入 B 站 cookies.txt...";
  }
  const feedback = biliCookieFeedback.value.trim();
  const authMessage = props.biliAuthStatus.message?.trim() || "";
  if (feedback && authMessage) {
    return `${feedback} · ${authMessage}`;
  }
  if (!feedback && !props.biliAuthStatus.loggedIn && biliCookieMode.value === "file" && !props.biliCookiesFile.trim()) {
    return "请先选择本地 B 站 cookies.txt 文件";
  }
  return feedback || authMessage || "当前未登录 B 站账号";
});

const biliCookieStatusTone = computed(() =>
  classifyCookieStatusTone(biliCookieDisplayMessage.value, biliCookieApplying.value)
);

const biliCookieSubmitLabel = computed(() => {
  if (biliCookieApplying.value) {
    return biliCookieMode.value === "browser" ? "获取中..." : "导入中...";
  }
  return biliCookieMode.value === "browser" ? "获取 Cookie" : "导入 Cookie";
});

const youtubeCookieDisplayMessage = computed(() => {
  if (youtubeCookieApplying.value) {
    return youtubeCookieMode.value === "browser"
      ? `正在从 ${getBrowserDisplayName(youtubeCookieBrowser.value)} 导入 Cookie 到本地...`
      : "正在导入 YouTube cookies.txt 到本地...";
  }
  const feedback = youtubeCookieFeedback.value.trim();
  const authMessage = props.youtubeAuthStatus.message?.trim() || "";
  if (feedback && authMessage) {
    return `${feedback} · ${authMessage}`;
  }
  if (!feedback && !props.youtubeAuthStatus.loggedIn && youtubeCookieMode.value === "file" && !props.youtubeCookiesFile.trim()) {
    return "请先选择本地 YouTube cookies.txt 文件";
  }
  if (!feedback && !props.youtubeAuthStatus.loggedIn && youtubeCookieMode.value === "browser") {
    return "当前未登录 YouTube 账号";
  }
  return feedback || authMessage || "当前未登录 YouTube 账号";
});

const youtubeCookieStatusTone = computed(() =>
  classifyCookieStatusTone(youtubeCookieDisplayMessage.value, youtubeCookieApplying.value)
);

const youtubeCookieSubmitLabel = computed(() => {
  if (youtubeCookieApplying.value) {
    return youtubeCookieMode.value === "browser" ? "获取中..." : "导入中...";
  }
  return youtubeCookieMode.value === "browser" ? "获取 Cookie" : "导入 Cookie";
});

defineExpose({
  openBiliCookieDialog,
  closeBiliCookieDialog,
  openYoutubeCookieDialog,
  closeYoutubeCookieDialog,
  clearBiliCookieFeedback,
  clearYoutubeCookieFeedback
});
</script>

<template>
  <!-- B 站 Cookie 导入弹窗 -->
  <Teleport to="body">
    <div
      v-if="biliCookieDialogOpen"
      class="cookie-import-backdrop"
      @click="closeBiliCookieDialog"
    ></div>
    <div v-if="biliCookieDialogOpen" class="cookie-import-layer">
      <div
        ref="biliCookieDialogRef"
        class="cookie-import-dialog"
        :class="{ dragging: biliCookieDialogDragging }"
        :style="{ left: `${biliCookieDialogPosition.x}px`, top: `${biliCookieDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="导入 B 站 Cookie"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
      >
        <!-- 顶部标题栏 -->
        <header
          class="cookie-import-head dialog-drag-handle"
          @pointerdown="handleDialogDragStart('bili-cookie', $event)"
        >
          <div class="cookie-import-head-left">
            <div class="cookie-import-brand-badge is-bili">
              <img :src="bilibiliLogo" alt="" aria-hidden="true" />
            </div>
            <div class="cookie-import-heading">
              <h3>导入 B 站 Cookie</h3>
              <p>同步登录态以解锁高画质与大会员视频</p>
            </div>
          </div>
          <button
            class="cookie-import-close"
            type="button"
            aria-label="关闭 B 站 Cookie 弹窗"
            @click="closeBiliCookieDialog"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round">
              <path d="M4 4l8 8M12 4l-8 8" />
            </svg>
          </button>
        </header>

        <!-- 主体内容区 -->
        <div class="cookie-import-body">
          <!-- 分段切换卡 -->
          <div class="cookie-import-segmented" role="tablist" aria-label="导入方式">
            <button
              type="button"
              role="tab"
              :aria-selected="biliCookieMode === 'browser'"
              :class="['cookie-seg-btn', { active: biliCookieMode === 'browser' }]"
              @click="biliCookieMode = 'browser'"
            >
              <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="9" cy="9" r="6.8" />
                <path d="M2.5 9h13" />
                <path d="M9 2.2a10.4 10.4 0 0 1 2.7 6.8A10.4 10.4 0 0 1 9 15.8a10.4 10.4 0 0 1-2.7-6.8A10.4 10.4 0 0 1 9 2.2Z" />
              </svg>
              <span>浏览器自动获取</span>
            </button>
            <button
              type="button"
              role="tab"
              :aria-selected="biliCookieMode === 'file'"
              :class="['cookie-seg-btn', { active: biliCookieMode === 'file' }]"
              @click="biliCookieMode = 'file'"
            >
              <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M10.5 2.5H5.2A1.7 1.7 0 0 0 3.5 4.2v9.6a1.7 1.7 0 0 0 1.7 1.7h7.6a1.7 1.7 0 0 0 1.7-1.7V6.5l-4-4Z" />
                <path d="M10.5 2.5v4h4" />
              </svg>
              <span>使用 Cookie 文件</span>
            </button>
          </div>

          <!-- Tab 1: 浏览器自动获取 -->
          <div v-if="biliCookieMode === 'browser'" class="cookie-import-pane">
            <label class="cookie-field-label">选择浏览器</label>
            <div class="cookie-import-select-wrap">
              <button
                type="button"
                class="cookie-select-trigger"
                :class="{ open: biliBrowserMenuOpen }"
                @click.stop="biliBrowserMenuOpen = !biliBrowserMenuOpen"
              >
                <span class="cookie-select-value">
                  <img
                    :src="getBrowserDisplayOption(biliCookieBrowser)?.icon"
                    alt=""
                    aria-hidden="true"
                    class="cookie-browser-icon"
                  />
                  <span>{{ getBrowserDisplayOption(biliCookieBrowser)?.label }}</span>
                </span>
                <svg
                  class="cookie-select-chevron"
                  :class="{ open: biliBrowserMenuOpen }"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="m4.5 6.2 3.5 3.6 3.5-3.6" />
                </svg>
              </button>

              <div v-if="biliBrowserMenuOpen" class="cookie-select-menu" role="listbox">
                <button
                  v-for="opt in browserDisplayOptions"
                  :key="opt.value"
                  type="button"
                  role="option"
                  :aria-selected="biliCookieBrowser === opt.value"
                  :class="['cookie-select-option', { active: biliCookieBrowser === opt.value }]"
                  @click="selectBiliBrowser(opt.value)"
                >
                  <span class="cookie-select-value">
                    <img :src="opt.icon" alt="" aria-hidden="true" class="cookie-browser-icon" />
                    <span>{{ opt.label }}</span>
                  </span>
                  <svg
                    v-if="biliCookieBrowser === opt.value"
                    class="cookie-select-check"
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.1"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="m3.5 8.3 2.8 2.8 6.2-6.2" />
                  </svg>
                </button>
              </div>
            </div>
            <p class="cookie-field-hint">
              提示：请先在所选浏览器中登录 B 站；部分浏览器读取时可能需要关闭窗口
            </p>
          </div>

          <!-- Tab 2: 使用 Cookie 文件 -->
          <div v-else class="cookie-import-pane">
            <label class="cookie-field-label">本地 Cookie 文件</label>
            <div
              v-if="!biliCookiesFile"
              class="cookie-file-dropzone"
              role="button"
              tabindex="0"
              @click="onPickBiliCookiesFile"
              @keydown.enter.prevent="onPickBiliCookiesFile"
            >
              <div class="cookie-dropzone-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" />
                  <path d="M14 2v6h6" />
                  <path d="M12 18v-6" />
                  <path d="m9.5 14.5 2.5-2.5 2.5 2.5" />
                </svg>
              </div>
              <p class="cookie-dropzone-title">点击选择本地 Cookie 文件</p>
              <p class="cookie-dropzone-sub">支持 Netscape 格式 .txt 文件</p>
            </div>

            <div v-else class="cookie-file-selected">
              <div class="cookie-file-info">
                <div class="cookie-file-badge">
                  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M11.5 2.5H5.8A1.8 1.8 0 0 0 4 4.3v11.4a1.8 1.8 0 0 0 1.8 1.8h8.4a1.8 1.8 0 0 0 1.8-1.8V7l-4.5-4.5Z" />
                    <path d="M11.5 2.5V7H16" />
                  </svg>
                </div>
                <div class="cookie-file-text">
                  <p class="cookie-file-name" :title="biliCookiesFile">{{ extractFileName(biliCookiesFile) }}</p>
                  <p class="cookie-file-path" :title="biliCookiesFile">{{ biliCookiesFile }}</p>
                </div>
              </div>
              <div class="cookie-file-actions">
                <button type="button" class="cookie-mini-link" @click="handleOpenBiliCookieLocation">打开位置</button>
                <button type="button" class="cookie-mini-link is-primary" @click="onPickBiliCookiesFile">重新选择</button>
              </div>
            </div>

            <input
              class="cookie-path-input"
              :value="biliCookiesFile"
              placeholder="或直接粘贴本地 cookies.txt 文件路径"
              @input="onUpdateBiliCookiesFile(($event.target as HTMLInputElement).value.trim())"
            />
          </div>

          <!-- 语义状态胶囊 -->
          <div :class="['cookie-status-pill', `tone-${biliCookieStatusTone}`]">
            <svg
              v-if="biliCookieStatusTone === 'success'"
              class="cookie-status-icon"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="2.1"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="m3.5 8.2 2.8 2.8 6.2-6.2" />
            </svg>
            <svg
              v-else-if="biliCookieStatusTone === 'error'"
              class="cookie-status-icon"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="8" cy="8" r="6" />
              <path d="M8 5.2v3.3" />
              <circle cx="8" cy="11" r="0.7" fill="currentColor" stroke="none" />
            </svg>
            <span
              v-else-if="biliCookieStatusTone === 'loading'"
              class="cookie-status-spinner"
              aria-hidden="true"
            ></span>
            <span v-else class="cookie-status-dot" aria-hidden="true"></span>
            <span class="cookie-status-text">{{ biliCookieDisplayMessage }}</span>
          </div>

          <!-- 底部操作按钮 -->
          <div class="cookie-import-actions">
            <button
              class="cookie-btn-secondary"
              type="button"
              :disabled="biliCookieRefreshing"
              @click="handleRefreshBiliAuthStatus"
            >
              <svg
                :class="['cookie-btn-icon', { spinning: biliCookieRefreshing }]"
                viewBox="0 0 18 18"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
                <path d="M14.6 3.5v3.2h-3.2" />
              </svg>
              <span>刷新状态</span>
            </button>
            <button
              class="cookie-btn-primary"
              type="button"
              :disabled="biliCookieApplying"
              @click="applyBiliCookieSource"
            >
              <span v-if="biliCookieApplying" class="cookie-btn-spinner" aria-hidden="true"></span>
              <svg
                v-else
                class="cookie-btn-icon"
                viewBox="0 0 18 18"
                fill="none"
                stroke="currentColor"
                stroke-width="1.85"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <circle cx="6.8" cy="9" r="3.2" />
                <path d="M10 9h5.2" />
                <path d="M13.2 9v2.4" />
                <path d="M15.2 9v1.8" />
              </svg>
              <span>{{ biliCookieSubmitLabel }}</span>
            </button>
          </div>

          <!-- 本地安全微声明 -->
          <p class="cookie-security-note">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="3" y="6.2" width="8" height="5.6" rx="1.5" />
              <path d="M4.8 6.2V4.6a2.2 2.2 0 0 1 4.4 0v1.6" />
            </svg>
            <span>Cookie 仅保存在本地设备，不会上传至第三方服务器</span>
          </p>
        </div>
      </div>
    </div>
  </Teleport>

  <!-- YouTube Cookie 导入弹窗 -->
  <Teleport to="body">
    <div
      v-if="youtubeCookieDialogOpen"
      class="cookie-import-backdrop"
      @click="closeYoutubeCookieDialog"
    ></div>
    <div v-if="youtubeCookieDialogOpen" class="cookie-import-layer">
      <div
        ref="youtubeCookieDialogRef"
        class="cookie-import-dialog"
        :class="{ dragging: youtubeCookieDialogDragging }"
        :style="{ left: `${youtubeCookieDialogPosition.x}px`, top: `${youtubeCookieDialogPosition.y}px` }"
        role="dialog"
        aria-modal="true"
        aria-label="导入 YouTube Cookie"
        @pointermove="handleDialogPointerMove"
        @pointerup="handleDialogPointerUp"
        @pointercancel="handleDialogPointerUp"
        @click.stop
      >
        <!-- 顶部标题栏 -->
        <header
          class="cookie-import-head dialog-drag-handle"
          @pointerdown="handleDialogDragStart('youtube-cookie', $event)"
        >
          <div class="cookie-import-head-left">
            <div class="cookie-import-brand-badge is-yt">
              <img :src="youtubeLogo" alt="" aria-hidden="true" />
            </div>
            <div class="cookie-import-heading">
              <h3>导入 YouTube Cookie</h3>
              <p>同步登录态以解锁高画质、会员与年龄限制视频</p>
            </div>
          </div>
          <button
            class="cookie-import-close"
            type="button"
            aria-label="关闭 YouTube Cookie 弹窗"
            @click="closeYoutubeCookieDialog"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round">
              <path d="M4 4l8 8M12 4l-8 8" />
            </svg>
          </button>
        </header>

        <!-- 主体内容区 -->
        <div class="cookie-import-body">
          <!-- 分段切换卡 -->
          <div class="cookie-import-segmented" role="tablist" aria-label="导入方式">
            <button
              type="button"
              role="tab"
              :aria-selected="youtubeCookieMode === 'browser'"
              :class="['cookie-seg-btn', { active: youtubeCookieMode === 'browser' }]"
              @click="youtubeCookieMode = 'browser'"
            >
              <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="9" cy="9" r="6.8" />
                <path d="M2.5 9h13" />
                <path d="M9 2.2a10.4 10.4 0 0 1 2.7 6.8A10.4 10.4 0 0 1 9 15.8a10.4 10.4 0 0 1-2.7-6.8A10.4 10.4 0 0 1 9 2.2Z" />
              </svg>
              <span>浏览器自动获取</span>
            </button>
            <button
              type="button"
              role="tab"
              :aria-selected="youtubeCookieMode === 'file'"
              :class="['cookie-seg-btn', { active: youtubeCookieMode === 'file' }]"
              @click="youtubeCookieMode = 'file'"
            >
              <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M10.5 2.5H5.2A1.7 1.7 0 0 0 3.5 4.2v9.6a1.7 1.7 0 0 0 1.7 1.7h7.6a1.7 1.7 0 0 0 1.7-1.7V6.5l-4-4Z" />
                <path d="M10.5 2.5v4h4" />
              </svg>
              <span>使用 Cookie 文件</span>
            </button>
          </div>

          <!-- Tab 1: 浏览器自动获取 -->
          <div v-if="youtubeCookieMode === 'browser'" class="cookie-import-pane">
            <label class="cookie-field-label">选择浏览器</label>
            <div class="cookie-import-select-wrap">
              <button
                type="button"
                class="cookie-select-trigger"
                :class="{ open: youtubeBrowserMenuOpen }"
                @click.stop="youtubeBrowserMenuOpen = !youtubeBrowserMenuOpen"
              >
                <span class="cookie-select-value">
                  <img
                    :src="getBrowserDisplayOption(youtubeCookieBrowser)?.icon"
                    alt=""
                    aria-hidden="true"
                    class="cookie-browser-icon"
                  />
                  <span>{{ getBrowserDisplayOption(youtubeCookieBrowser)?.label }}</span>
                </span>
                <svg
                  class="cookie-select-chevron"
                  :class="{ open: youtubeBrowserMenuOpen }"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="m4.5 6.2 3.5 3.6 3.5-3.6" />
                </svg>
              </button>

              <div v-if="youtubeBrowserMenuOpen" class="cookie-select-menu" role="listbox">
                <button
                  v-for="opt in browserDisplayOptions"
                  :key="opt.value"
                  type="button"
                  role="option"
                  :aria-selected="youtubeCookieBrowser === opt.value"
                  :class="['cookie-select-option', { active: youtubeCookieBrowser === opt.value }]"
                  @click="selectYoutubeBrowser(opt.value)"
                >
                  <span class="cookie-select-value">
                    <img :src="opt.icon" alt="" aria-hidden="true" class="cookie-browser-icon" />
                    <span>{{ opt.label }}</span>
                  </span>
                  <svg
                    v-if="youtubeCookieBrowser === opt.value"
                    class="cookie-select-check"
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.1"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="m3.5 8.3 2.8 2.8 6.2-6.2" />
                  </svg>
                </button>
              </div>
            </div>
            <p class="cookie-field-hint">
              提示：请先在所选浏览器中登录 YouTube；部分浏览器读取时可能需要关闭窗口
            </p>
          </div>

          <!-- Tab 2: 使用 Cookie 文件 -->
          <div v-else class="cookie-import-pane">
            <label class="cookie-field-label">本地 Cookie 文件</label>
            <div
              v-if="!youtubeCookiesFile"
              class="cookie-file-dropzone"
              role="button"
              tabindex="0"
              @click="onPickYoutubeCookiesFile"
              @keydown.enter.prevent="onPickYoutubeCookiesFile"
            >
              <div class="cookie-dropzone-icon">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" />
                  <path d="M14 2v6h6" />
                  <path d="M12 18v-6" />
                  <path d="m9.5 14.5 2.5-2.5 2.5 2.5" />
                </svg>
              </div>
              <p class="cookie-dropzone-title">点击选择本地 Cookie 文件</p>
              <p class="cookie-dropzone-sub">支持 Netscape 格式 .txt 文件</p>
            </div>

            <div v-else class="cookie-file-selected">
              <div class="cookie-file-info">
                <div class="cookie-file-badge">
                  <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M11.5 2.5H5.8A1.8 1.8 0 0 0 4 4.3v11.4a1.8 1.8 0 0 0 1.8 1.8h8.4a1.8 1.8 0 0 0 1.8-1.8V7l-4.5-4.5Z" />
                    <path d="M11.5 2.5V7H16" />
                  </svg>
                </div>
                <div class="cookie-file-text">
                  <p class="cookie-file-name" :title="youtubeCookiesFile">{{ extractFileName(youtubeCookiesFile) }}</p>
                  <p class="cookie-file-path" :title="youtubeCookiesFile">{{ youtubeCookiesFile }}</p>
                </div>
              </div>
              <div class="cookie-file-actions">
                <button type="button" class="cookie-mini-link" @click="handleOpenYoutubeCookieLocation">打开位置</button>
                <button type="button" class="cookie-mini-link is-primary" @click="onPickYoutubeCookiesFile">重新选择</button>
              </div>
            </div>

            <input
              class="cookie-path-input"
              :value="youtubeCookiesFile"
              placeholder="或直接粘贴本地 cookies.txt 文件路径"
              @input="onUpdateYoutubeCookiesFile(($event.target as HTMLInputElement).value.trim())"
            />
          </div>

          <!-- 语义状态胶囊 -->
          <div :class="['cookie-status-pill', `tone-${youtubeCookieStatusTone}`]">
            <svg
              v-if="youtubeCookieStatusTone === 'success'"
              class="cookie-status-icon"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="2.1"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="m3.5 8.2 2.8 2.8 6.2-6.2" />
            </svg>
            <svg
              v-else-if="youtubeCookieStatusTone === 'error'"
              class="cookie-status-icon"
              viewBox="0 0 16 16"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="8" cy="8" r="6" />
              <path d="M8 5.2v3.3" />
              <circle cx="8" cy="11" r="0.7" fill="currentColor" stroke="none" />
            </svg>
            <span
              v-else-if="youtubeCookieStatusTone === 'loading'"
              class="cookie-status-spinner"
              aria-hidden="true"
            ></span>
            <span v-else class="cookie-status-dot" aria-hidden="true"></span>
            <span class="cookie-status-text">{{ youtubeCookieDisplayMessage }}</span>
          </div>

          <!-- 底部操作按钮 -->
          <div class="cookie-import-actions">
            <button
              class="cookie-btn-secondary"
              type="button"
              :disabled="youtubeCookieRefreshing"
              @click="handleRefreshYoutubeAuthStatus"
            >
              <svg
                :class="['cookie-btn-icon', { spinning: youtubeCookieRefreshing }]"
                viewBox="0 0 18 18"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
                <path d="M14.6 3.5v3.2h-3.2" />
              </svg>
              <span>刷新状态</span>
            </button>
            <button
              class="cookie-btn-primary"
              type="button"
              :disabled="youtubeCookieApplying"
              @click="applyYoutubeCookieSource"
            >
              <span v-if="youtubeCookieApplying" class="cookie-btn-spinner" aria-hidden="true"></span>
              <svg
                v-else
                class="cookie-btn-icon"
                viewBox="0 0 18 18"
                fill="none"
                stroke="currentColor"
                stroke-width="1.85"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <circle cx="6.8" cy="9" r="3.2" />
                <path d="M10 9h5.2" />
                <path d="M13.2 9v2.4" />
                <path d="M15.2 9v1.8" />
              </svg>
              <span>{{ youtubeCookieSubmitLabel }}</span>
            </button>
          </div>

          <!-- 本地安全微声明 -->
          <p class="cookie-security-note">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <rect x="3" y="6.2" width="8" height="5.6" rx="1.5" />
              <path d="M4.8 6.2V4.6a2.2 2.2 0 0 1 4.4 0v1.6" />
            </svg>
            <span>Cookie 仅保存在本地设备，不会上传至第三方服务器</span>
          </p>
        </div>
      </div>
    </div>
  </Teleport>

  <!-- Chrome 关闭确认弹窗 -->
  <Teleport to="body">
    <div
      v-if="chromeCookieConfirmOpen"
      class="confirm-backdrop"
      @click="closeChromeCookieConfirm"
    >
      <div
        class="confirm-panel"
        role="dialog"
        aria-modal="true"
        aria-label="Chrome Cookie 导入确认"
        @click.stop
      >
        <div class="chrome-cookie-confirm-title">
          <img
            class="chrome-cookie-confirm-title-logo"
            :src="chromeBrowserLogo"
            alt="Chrome"
          />
          <p class="section-label">Chrome Cookie 导入</p>
        </div>
        <h3 class="chrome-cookie-confirm-heading">需要先关闭 Chrome</h3>
        <p class="helper-text chrome-cookie-confirm-message">{{ chromeCookieConfirmMessage }}</p>
        <div class="inline-actions">
          <button
            class="ghost-btn"
            type="button"
            :disabled="chromeCookieConfirmLoading"
            @click="closeChromeCookieConfirm"
          >
            取消
          </button>
          <button
            class="primary-btn"
            type="button"
            :disabled="chromeCookieConfirmLoading"
            @click="confirmChromeCookieImport"
          >
            {{ chromeCookieConfirmLoading ? "正在关闭 Chrome..." : "确定" }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
/* 模态遮罩层：半透明压暗但不模糊后方应用 */
.cookie-import-backdrop {
  position: fixed;
  inset: 0;
  z-index: 39;
  background: rgba(15, 23, 42, 0.28);
}

.cookie-import-layer {
  position: fixed;
  inset: 0;
  z-index: 40;
  pointer-events: none;
}

/* 弹窗主体：随全局主题变量切换且不透底 */
.cookie-import-dialog {
  position: fixed;
  width: min(432px, calc(100vw - 32px));
  pointer-events: auto;
  display: flex;
  flex-direction: column;
  border-radius: 22px;
  background: var(--panel-card-bg, #ffffff);
  border: 1px solid var(--panel-border, rgba(15, 23, 42, 0.08));
  box-shadow:
    0 20px 50px rgba(15, 23, 42, 0.2),
    0 4px 14px rgba(15, 23, 42, 0.08);
  color: var(--app-text, #1e293b);
  overflow: visible;
  box-sizing: border-box;
}

.cookie-import-dialog.dragging {
  user-select: none;
}

/* 顶部标题栏 */
.cookie-import-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 22px 15px 24px;
  border-bottom: 1px solid var(--panel-border-soft, rgba(148, 163, 184, 0.18));
  border-radius: 22px 22px 0 0;
  background: transparent;
  cursor: move;
}

.cookie-import-head-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.cookie-import-brand-badge {
  width: 38px;
  height: 38px;
  flex: 0 0 38px;
  border-radius: 12px;
  display: grid;
  place-items: center;
}

.cookie-import-brand-badge.is-bili {
  background: color-mix(in srgb, #00aeec 14%, var(--panel-surface, #ffffff));
}

.cookie-import-brand-badge.is-yt {
  background: color-mix(in srgb, #ef4444 13%, var(--panel-surface, #ffffff));
}

.cookie-import-brand-badge img {
  width: 22px;
  height: 22px;
  object-fit: contain;
  display: block;
}

.cookie-import-heading {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.cookie-import-heading h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 700;
  line-height: 1.28;
  color: var(--heading-text, #1e293b);
  letter-spacing: 0.01em;
}

.cookie-import-heading p {
  margin: 0;
  font-size: 12px;
  line-height: 1.35;
  color: var(--muted-text, #94a3b8);
}

.cookie-import-close {
  width: 32px;
  height: 32px;
  flex: 0 0 32px;
  padding: 0;
  border: none;
  border-radius: 10px;
  background: transparent;
  color: var(--muted-text, #94a3b8);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background 0.16s ease, color 0.16s ease, transform 0.14s ease;
}

.cookie-import-close svg {
  width: 15px;
  height: 15px;
}

.cookie-import-close:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 8%, transparent);
  color: var(--heading-text, #334155);
}

.cookie-import-close:active {
  transform: scale(0.94);
}

/* 去套娃主体区 */
.cookie-import-body {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 20px 24px 22px;
}

/* 分段切换卡（Segmented Control） */
.cookie-import-segmented {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 4px;
  padding: 4px;
  border-radius: 12px;
  background: var(--parse-panel-bg, #f4f2ed);
  border: 1px solid var(--panel-border-soft, transparent);
}

.cookie-seg-btn {
  height: 36px;
  padding: 0 12px;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: var(--muted-text, #64748b);
  font-size: 13px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  cursor: pointer;
  transition: background 0.2s ease, color 0.2s ease, box-shadow 0.2s ease;
}

.cookie-seg-btn svg {
  width: 15px;
  height: 15px;
  flex: 0 0 auto;
}

.cookie-seg-btn:hover:not(.active) {
  color: var(--heading-text, #334155);
}

.cookie-seg-btn.active {
  background: var(--field-bg, #ffffff);
  color: color-mix(in srgb, #3b82f6 88%, var(--heading-text, #2563eb));
  font-weight: 600;
  box-shadow: 0 2px 6px rgba(15, 23, 42, 0.08);
}

/* 表单面板 */
.cookie-import-pane {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.cookie-field-label {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--soft-text, var(--muted-text, #475569));
  line-height: 1.3;
}

/* 自定义居中浏览器选择器 */
.cookie-import-select-wrap {
  position: relative;
}

.cookie-select-trigger {
  position: relative;
  width: 100%;
  height: 44px;
  padding: 0 38px;
  border-radius: 12px;
  background: var(--parse-panel-bg, #f8f7f4);
  border: 1px solid var(--panel-border-soft, #eae6df);
  color: var(--heading-text, #1e293b);
  font-size: 14px;
  font-weight: 500;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  cursor: pointer;
  box-sizing: border-box;
  transition: background 0.18s ease, border-color 0.18s ease, box-shadow 0.18s ease;
}

.cookie-select-trigger:hover {
  border-color: var(--panel-border, #d6d1c7);
}

.cookie-select-trigger.open,
.cookie-select-trigger:focus-visible {
  outline: none;
  background: var(--field-bg, #ffffff);
  border-color: #3b82f6;
  box-shadow: 0 0 0 3px rgba(59, 130, 246, 0.15);
}

.cookie-select-value {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.cookie-browser-icon {
  width: 20px;
  height: 20px;
  flex: 0 0 20px;
  object-fit: contain;
  display: block;
}

.cookie-select-chevron {
  position: absolute;
  right: 14px;
  width: 16px;
  height: 16px;
  color: var(--muted-text, #94a3b8);
  transition: transform 0.18s ease;
}

.cookie-select-chevron.open {
  transform: rotate(180deg);
  color: #3b82f6;
}

.cookie-select-menu {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  right: 0;
  z-index: 20;
  padding: 6px;
  border-radius: 14px;
  background: var(--panel-card-bg, #ffffff);
  border: 1px solid var(--panel-border, rgba(15, 23, 42, 0.08));
  box-shadow:
    0 14px 32px rgba(15, 23, 42, 0.2),
    0 2px 6px rgba(15, 23, 42, 0.08);
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.cookie-select-option {
  position: relative;
  width: 100%;
  height: 38px;
  padding: 0 34px;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: var(--app-text, #334155);
  font-size: 13.5px;
  font-weight: 500;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background 0.14s ease, color 0.14s ease;
}

.cookie-select-option:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 7%, transparent);
  color: var(--heading-text, #0f172a);
}

.cookie-select-option.active {
  background: color-mix(in srgb, #3b82f6 14%, transparent);
  color: color-mix(in srgb, #3b82f6 88%, var(--heading-text, #2563eb));
  font-weight: 600;
}

.cookie-select-check {
  position: absolute;
  right: 12px;
  width: 15px;
  height: 15px;
  color: #3b82f6;
}

.cookie-field-hint {
  margin: 2px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--muted-text, #94a3b8);
}

/* Cookie 文件选择虚线卡片 */
.cookie-file-dropzone {
  padding: 20px 16px;
  border-radius: 14px;
  background: var(--parse-panel-bg, #faf9f6);
  border: 1.5px dashed var(--panel-border, #ddd9d0);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  cursor: pointer;
  text-align: center;
  transition: background 0.18s ease, border-color 0.18s ease;
}

.cookie-file-dropzone:hover {
  background: color-mix(in srgb, #3b82f6 9%, var(--parse-panel-bg, #eff6ff));
  border-color: color-mix(in srgb, #3b82f6 55%, var(--panel-border, #93c5fd));
}

.cookie-dropzone-icon {
  width: 38px;
  height: 38px;
  margin-bottom: 4px;
  border-radius: 11px;
  background: var(--field-bg, #ffffff);
  border: 1px solid var(--panel-border-soft, rgba(15, 23, 42, 0.06));
  color: #3b82f6;
  display: grid;
  place-items: center;
  box-shadow: 0 3px 10px rgba(15, 23, 42, 0.06);
}

.cookie-dropzone-icon svg {
  width: 20px;
  height: 20px;
}

.cookie-dropzone-title {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--heading-text, #334155);
}

.cookie-dropzone-sub {
  margin: 0;
  font-size: 12px;
  color: var(--muted-text, #94a3b8);
}

/* 已选文件卡片 */
.cookie-file-selected {
  padding: 12px 14px;
  border-radius: 14px;
  background: var(--parse-panel-bg, #faf9f6);
  border: 1px solid var(--panel-border-soft, #eae6df);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.cookie-file-info {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex: 1 1 auto;
}

.cookie-file-badge {
  width: 34px;
  height: 34px;
  flex: 0 0 34px;
  border-radius: 10px;
  background: color-mix(in srgb, #3b82f6 14%, var(--panel-surface, #eff6ff));
  color: #3b82f6;
  display: grid;
  place-items: center;
}

.cookie-file-badge svg {
  width: 17px;
  height: 17px;
}

.cookie-file-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.cookie-file-name {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--heading-text, #1e293b);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cookie-file-path {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-text, #94a3b8);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cookie-file-actions {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: 0 0 auto;
}

.cookie-mini-link {
  padding: 5px 9px;
  border-radius: 8px;
  border: 1px solid var(--panel-border-soft, #e2e8f0);
  background: var(--field-bg, #ffffff);
  color: var(--app-text, #475569);
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease, border-color 0.15s ease;
}

.cookie-mini-link:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 7%, var(--field-bg, #ffffff));
  color: var(--heading-text, #1e293b);
}

.cookie-mini-link.is-primary {
  color: color-mix(in srgb, #3b82f6 88%, var(--heading-text, #2563eb));
  border-color: color-mix(in srgb, #3b82f6 34%, var(--panel-border-soft, #bfdbfe));
  background: color-mix(in srgb, #3b82f6 12%, var(--panel-surface, #eff6ff));
}

.cookie-mini-link.is-primary:hover {
  background: color-mix(in srgb, #3b82f6 20%, var(--panel-surface, #dbeafe));
}

.cookie-path-input {
  width: 100%;
  height: 36px;
  padding: 0 12px;
  border-radius: 10px;
  background: var(--parse-panel-bg, #f8f7f4);
  border: 1px solid var(--panel-border-soft, #eae6df);
  color: var(--heading-text, #334155);
  font-size: 12.5px;
  box-sizing: border-box;
  transition: background 0.16s ease, border-color 0.16s ease, box-shadow 0.16s ease;
}

.cookie-path-input::placeholder {
  color: var(--muted-text, #94a3b8);
}

.cookie-path-input:focus {
  outline: none;
  background: var(--field-bg, #ffffff);
  border-color: #3b82f6;
  box-shadow: 0 0 0 3px rgba(59, 130, 246, 0.15);
}

/* 柔和语义状态胶囊（随主题动态混色） */
.cookie-status-pill {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 9px 14px;
  border-radius: 10px;
  font-size: 13px;
  line-height: 1.45;
  text-align: left;
  white-space: pre-line;
}

.cookie-status-pill.tone-warning {
  background: color-mix(in srgb, #f59e0b 12%, var(--panel-surface, #fffbeb));
  border: 1px solid color-mix(in srgb, #f59e0b 30%, var(--panel-border-soft, #fde68a));
  color: color-mix(in srgb, #d97706 82%, var(--heading-text, #b45309));
}

.cookie-status-pill.tone-success {
  background: color-mix(in srgb, #10b981 12%, var(--panel-surface, #ecfdf5));
  border: 1px solid color-mix(in srgb, #10b981 30%, var(--panel-border-soft, #d1fae5));
  color: color-mix(in srgb, #059669 84%, var(--heading-text, #047857));
}

.cookie-status-pill.tone-error {
  background: color-mix(in srgb, #ef4444 12%, var(--panel-surface, #fef2f2));
  border: 1px solid color-mix(in srgb, #ef4444 30%, var(--panel-border-soft, #fee2e2));
  color: color-mix(in srgb, #dc2626 84%, var(--heading-text, #dc2626));
}

.cookie-status-pill.tone-loading {
  background: color-mix(in srgb, #3b82f6 12%, var(--panel-surface, #eff6ff));
  border: 1px solid color-mix(in srgb, #3b82f6 28%, var(--panel-border-soft, #dbeafe));
  color: color-mix(in srgb, #2563eb 86%, var(--heading-text, #2563eb));
}

.cookie-status-dot {
  width: 7px;
  height: 7px;
  flex: 0 0 7px;
  border-radius: 999px;
  background: #f59e0b;
}

.cookie-status-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 15px;
}

.cookie-status-spinner {
  width: 14px;
  height: 14px;
  flex: 0 0 14px;
  border-radius: 999px;
  border: 2px solid color-mix(in srgb, currentColor 25%, transparent);
  border-top-color: currentColor;
  animation: cookieSpin 0.8s linear infinite;
}

.cookie-status-text {
  min-width: 0;
  word-break: break-word;
}

/* 底部双操作按钮 */
.cookie-import-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.cookie-btn-secondary,
.cookie-btn-primary {
  flex: 1 1 0;
  height: 40px;
  padding: 0 16px;
  border-radius: 11px;
  font-size: 13.5px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  cursor: pointer;
  transition:
    background 0.18s ease,
    border-color 0.18s ease,
    color 0.18s ease,
    transform 0.14s ease,
    box-shadow 0.18s ease;
}

.cookie-btn-secondary {
  background: var(--ghost-btn-bg, var(--parse-panel-bg, #f8f7f4));
  border: 1px solid var(--ghost-btn-border, var(--panel-border-soft, #eae6df));
  color: var(--ghost-btn-text, var(--heading-text, #334155));
}

.cookie-btn-secondary:hover:not(:disabled) {
  background: color-mix(in srgb, #3b82f6 11%, var(--panel-surface, #eff6ff));
  border-color: color-mix(in srgb, #3b82f6 38%, var(--panel-border-soft, #bfdbfe));
  color: color-mix(in srgb, #3b82f6 88%, var(--heading-text, #2563eb));
}

.cookie-btn-secondary:active:not(:disabled) {
  transform: scale(0.985);
}

.cookie-btn-primary {
  border: none;
  background: linear-gradient(135deg, #2563eb 0%, #3b82f6 100%);
  color: #ffffff;
  box-shadow: 0 6px 16px rgba(37, 99, 235, 0.22);
}

.cookie-btn-primary:hover:not(:disabled) {
  transform: translateY(-1px);
  box-shadow: 0 10px 22px rgba(37, 99, 235, 0.3);
  filter: brightness(1.04);
}

.cookie-btn-primary:active:not(:disabled) {
  transform: scale(0.985);
}

.cookie-btn-secondary:disabled,
.cookie-btn-primary:disabled {
  opacity: 0.65;
  cursor: not-allowed;
}

.cookie-btn-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 auto;
}

.cookie-btn-icon.spinning {
  animation: cookieSpin 0.8s linear infinite;
}

.cookie-btn-spinner {
  width: 14px;
  height: 14px;
  border-radius: 999px;
  border: 2px solid rgba(255, 255, 255, 0.35);
  border-top-color: #ffffff;
  animation: cookieSpin 0.8s linear infinite;
}

/* 本地安全微声明 */
.cookie-security-note {
  margin: -4px 0 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  font-size: 11.5px;
  line-height: 1.4;
  color: var(--muted-text, #94a3b8);
}

.cookie-security-note svg {
  width: 12px;
  height: 12px;
  flex: 0 0 auto;
  opacity: 0.85;
}

@keyframes cookieSpin {
  to {
    transform: rotate(360deg);
  }
}
</style>
