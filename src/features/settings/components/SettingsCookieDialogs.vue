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
import CenteredSelect from "../../download/components/CenteredSelect.vue";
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

const biliCookieDialogOpen = ref(false);
const youtubeCookieDialogOpen = ref(false);
const biliCookieMode = ref<"browser" | "file">("browser");
const biliCookieBrowser = ref("chrome");
const biliCookieApplying = ref(false);
const biliCookieFeedback = ref("");
const youtubeCookieMode = ref<"browser" | "file">("browser");
const youtubeCookieBrowser = ref("chrome");
const youtubeCookieBrowserProfile = ref("");
const youtubeCookieApplying = ref(false);
const youtubeCookieFeedback = ref("");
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
  const w = el?.offsetWidth ?? 420;
  const h = el?.offsetHeight ?? 360;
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

onMounted(() => {
  window.addEventListener("resize", handleWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener("resize", handleWindowResize);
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
  biliCookieFeedback.value = "";
  await Promise.resolve(props.onRefreshBiliAuthStatus());
}

async function handleRefreshYoutubeAuthStatus() {
  youtubeCookieFeedback.value = "";
  await Promise.resolve(props.onRefreshYoutubeAuthStatus());
}

function closeBiliCookieDialog() {
  biliCookieFeedback.value = "";
  biliCookieDialogOpen.value = false;
  stopDraggingForKey("bili-cookie");
}

async function openBiliCookieDialog() {
  biliCookieFeedback.value = "";
  biliCookieDialogOpen.value = true;
  await centerDialog("bili-cookie");
}

async function openYoutubeCookieDialog(options?: { resetToBrowser?: boolean }) {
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
    chromeCookieConfirmMessage.value = `检测到你选择了 Chrome。点击确定后会强制关闭 ${chromeProcessLabel} 及相关进程，然后再从 Chrome 自动导入 B站 Cookie。点击取消将关闭弹窗，并且不执行导入。`;
    chromeCookieConfirmOpen.value = true;
    return;
  }

  await performBiliCookieSourceImport();
}

async function performBiliCookieSourceImport() {
  const browserLabel = biliCookieBrowser.value;
  biliCookieApplying.value = true;
  biliCookieFeedback.value = biliCookieMode.value === "browser"
    ? `正在从 ${browserLabel} 浏览器获取 Cookie...`
    : "正在导入 B站 cookies.txt...";
  try {
    if (biliCookieMode.value === "browser") {
      const auth = await props.onImportBiliBrowserCookies(biliCookieBrowser.value);
      biliCookieFeedback.value = auth?.loggedIn
        ? `已从 ${browserLabel} 浏览器导入 B 站 Cookie`
        : `从 ${browserLabel} 浏览器读取到了 Cookie，但未识别到有效 B 站登录态，请先在浏览器中登录 B 站`;
    } else {
      props.onUpdateBiliCookieMode("file");
      await props.onImportBiliCookiesFile(props.biliCookiesFile);
      biliCookieFeedback.value = "B站 cookies.txt 导入已完成，请查看主界面状态提示";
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
  const browserLabel = youtubeCookieBrowser.value;
  props.onUpdateYoutubeCookiesFromBrowser(youtubeCookieBrowser.value);
  props.onUpdateYoutubeCookiesFromBrowserProfile(browserProfile);
  youtubeCookieApplying.value = true;
  youtubeCookieFeedback.value = youtubeCookieMode.value === "browser"
    ? `正在从 ${browserLabel} 浏览器导入 Cookie 到本地...`
    : "正在导入 YouTube cookies.txt 到本地...";
  try {
    if (youtubeCookieMode.value === "browser") {
      const importedPath = await props.onImportYoutubeBrowserCookies(youtubeCookieBrowser.value, browserProfile || undefined);
      youtubeCookieFeedback.value = importedPath
        ? `已从 ${browserLabel} 浏览器导入 Cookie 到本地`
        : `从 ${browserLabel} 浏览器导入的 Cookie 未通过登录态校验，请先在浏览器中登录 YouTube`;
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

function biliCookieStatusMessage(): string {
  const feedback = biliCookieFeedback.value.trim();
  const authMessage = props.biliAuthStatus.message?.trim() || "";
  if (feedback && authMessage) {
    return `${feedback} · ${authMessage}`;
  }
  if (!feedback && !props.biliAuthStatus.loggedIn && biliCookieMode.value === "file" && !props.biliCookiesFile.trim()) {
    return "请先选择本地 B站 cookies.txt 文件";
  }
  return feedback || authMessage || "cookies.none_active";
}

function biliCookieSubmitLabel() {
  if (biliCookieApplying.value) {
    return biliCookieMode.value === "browser" ? "获取中..." : "导入中...";
  }
  return biliCookieMode.value === "browser" ? "获取Cookie" : "导入Cookie";
}

function cookieStatusTone(message: string): "success" | "error" | "" {
  const normalized = message.trim();
  if (!normalized) return "";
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
    normalized.includes("未登录")
    || normalized.includes("失败")
    || normalized.includes("请先选择")
    || normalized.includes("不存在")
    || normalized.includes("未配置")
    || normalized.includes("未检测")
    || normalized.includes("当前未")
  ) {
    return "error";
  }
  return "";
}

function cookieStatusColor(message: string): string {
  const tone = cookieStatusTone(message);
  if (tone === "success") return "#22c55e";
  if (tone === "error") return "#dc2626";
  return "";
}

const biliCookieStatusTone = computed(() => cookieStatusTone(
  biliCookieApplying.value
    ? (biliCookieMode.value === "browser"
        ? `正在从 ${biliCookieBrowser.value} 浏览器获取 Cookie...`
        : "正在导入 B站 cookies.txt...")
    : biliCookieStatusMessage()
));

const biliCookieStatusColor = computed(() => cookieStatusColor(
  biliCookieApplying.value
    ? (biliCookieMode.value === "browser"
        ? `正在从 ${biliCookieBrowser.value} 浏览器获取 Cookie...`
        : "正在导入 B站 cookies.txt...")
    : biliCookieStatusMessage()
));

function youtubeCookieStatusMessage(): string {
  const feedback = youtubeCookieFeedback.value.trim();
  const authMessage = props.youtubeAuthStatus.message?.trim() || "";
  if (feedback && authMessage) {
    return `${feedback} · ${authMessage}`;
  }
  if (!feedback && !props.youtubeAuthStatus.loggedIn && youtubeCookieMode.value === "browser") {
    return "当前未登录 YouTube 站账号";
  }
  return feedback || authMessage || "cookies.none_active";
}

function youtubeCookieSubmitLabel(): string {
  if (youtubeCookieApplying.value) {
    return youtubeCookieMode.value === "browser" ? "导入中..." : "导入中...";
  }
  return youtubeCookieMode.value === "browser" ? "导入浏览器Cookie" : "导入Cookie文件";
}

const youtubeCookieStatusTone = computed(() => cookieStatusTone(
  youtubeCookieApplying.value
    ? (youtubeCookieMode.value === "browser"
        ? `正在从 ${youtubeCookieBrowserProfile.value.trim() ? `${youtubeCookieBrowser.value}:${youtubeCookieBrowserProfile.value.trim()}` : youtubeCookieBrowser.value} 浏览器导入 Cookie 到本地...`
        : "正在导入 YouTube cookies.txt 到本地...")
    : youtubeCookieStatusMessage()
));

const youtubeCookieStatusColor = computed(() => cookieStatusColor(
  youtubeCookieApplying.value
    ? (youtubeCookieMode.value === "browser"
        ? `正在从 ${youtubeCookieBrowserProfile.value.trim() ? `${youtubeCookieBrowser.value}:${youtubeCookieBrowserProfile.value.trim()}` : youtubeCookieBrowser.value} 浏览器导入 Cookie 到本地...`
        : "正在导入 YouTube cookies.txt 到本地...")
    : youtubeCookieStatusMessage()
));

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
  <Teleport to="body">
    <div
        v-if="biliCookieDialogOpen"
        class="settings-preset-dialog-backdrop youtube-cookie-dialog-backdrop"
        @click="closeBiliCookieDialog"
    ></div>
    <div
        v-if="biliCookieDialogOpen"
        class="bili-auth-dialog-layer"
    >
      <div
          ref="biliCookieDialogRef"
          class="bili-auth-dialog bili-auth-dialog-compact youtube-cookie-source-dialog"
          :class="{ dragging: biliCookieDialogDragging }"
          :style="{ left: `${biliCookieDialogPosition.x}px`, top: `${biliCookieDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-label="B站 Cookie 登录"
          @pointermove="handleDialogPointerMove"
          @pointerup="handleDialogPointerUp"
          @pointercancel="handleDialogPointerUp"
          @click.stop
      >
        <div
            class="bili-auth-dialog-head dialog-drag-handle"
            @pointerdown="handleDialogDragStart('bili-cookie', $event)"
        >
          <div class="youtube-cookie-dialog-title">
            <img :src="bilibiliLogo" alt="" aria-hidden="true" class="youtube-cookie-dialog-title-logo" />
            <h3>导入B站 Cookie</h3>
          </div>
          <button class="bili-auth-dialog-close" type="button" aria-label="关闭 B站 Cookie 弹窗" @click="closeBiliCookieDialog">
            ×
          </button>
        </div>

        <section class="bili-auth-panel bili-auth-panel-single youtube-cookie-source-panel">
          <div class="youtube-cookie-source-form">
            <fieldset class="youtube-cookie-fieldset youtube-cookie-source-fieldset">
              <label class="youtube-cookie-radio">
                <input
                    v-model="biliCookieMode"
                    type="radio"
                    value="browser"
                />
                <span class="youtube-cookie-radio-indicator" aria-hidden="true"></span>
                <span>浏览器自动获取</span>
              </label>
              <label class="youtube-cookie-radio">
                <input
                    v-model="biliCookieMode"
                    type="radio"
                    value="file"
                />
                <span class="youtube-cookie-radio-indicator" aria-hidden="true"></span>
                <span>使用 cookie 文件</span>
              </label>
            </fieldset>

            <fieldset v-if="biliCookieMode !== 'file'" class="youtube-cookie-fieldset">
              <label class="youtube-cookie-field">
                <span>浏览器:</span>
                <CenteredSelect
                    v-model="biliCookieBrowser"
                    class="youtube-cookie-browser-select"
                    :options="youtubeCookieBrowserOptions"
                />
              </label>
            </fieldset>

            <fieldset v-if="biliCookieMode !== 'browser'" class="youtube-cookie-fieldset">
              <label class="youtube-cookie-field">
                <span>cookie文件</span>
                <div class="youtube-cookie-file-picker">
                  <input
                      :value="biliCookiesFile"
                      placeholder="选择本地 cookies.txt 文件路径"
                      @input="onUpdateBiliCookiesFile(($event.target as HTMLInputElement).value.trim())"
                  />
                  <button class="ghost-btn" type="button" @click="onPickBiliCookiesFile">浏览</button>
                </div>
              </label>
            </fieldset>

            <p class="bili-auth-inline-tip" :class="biliCookieStatusTone" :style="{ color: biliCookieStatusColor }">
              {{
                biliCookieApplying
                    ? (biliCookieMode === "browser"
                        ? `正在从 ${biliCookieBrowser} 浏览器获取 Cookie...`
                        : "正在导入 B站 cookies.txt...")
                    : biliCookieStatusMessage()
              }}
            </p>

            <div class="inline-actions youtube-cookie-source-actions">
              <button class="ghost-btn" type="button" @click="handleRefreshBiliAuthStatus">刷新状态</button>
              <button
                  v-if="biliCookiesFile"
                  class="ghost-btn"
                  type="button"
                  @click="handleOpenBiliCookieLocation"
              >
                打开 Cookie 位置
              </button>
              <button
                  class="primary-btn"
                  type="button"
                  :disabled="biliCookieApplying"
                  @click="applyBiliCookieSource"
              >
                {{ biliCookieSubmitLabel() }}
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  </Teleport>

  <Teleport to="body">
    <div
        v-if="youtubeCookieDialogOpen"
        class="settings-preset-dialog-backdrop youtube-cookie-dialog-backdrop"
        @click="closeYoutubeCookieDialog"
    ></div>
    <div
        v-if="youtubeCookieDialogOpen"
        class="bili-auth-dialog-layer"
    >
      <div
          ref="youtubeCookieDialogRef"
          class="bili-auth-dialog bili-auth-dialog-compact youtube-cookie-source-dialog"
          :class="{ dragging: youtubeCookieDialogDragging }"
          :style="{ left: `${youtubeCookieDialogPosition.x}px`, top: `${youtubeCookieDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-label="YouTube Cookie 登录"
          @pointermove="handleDialogPointerMove"
          @pointerup="handleDialogPointerUp"
          @pointercancel="handleDialogPointerUp"
          @click.stop
      >
        <div
            class="bili-auth-dialog-head dialog-drag-handle"
            @pointerdown="handleDialogDragStart('youtube-cookie', $event)"
        >
          <div class="youtube-cookie-dialog-title">
            <img :src="youtubeLogo" alt="" aria-hidden="true" class="youtube-cookie-dialog-title-logo" />
            <h3>导入 YouTube Cookie</h3>
          </div>
          <button class="bili-auth-dialog-close" type="button" aria-label="关闭 YouTube Cookie 弹窗" @click="closeYoutubeCookieDialog">
            ×
          </button>
        </div>

        <section class="bili-auth-panel bili-auth-panel-single youtube-cookie-source-panel">
          <div class="youtube-cookie-source-form">
            <fieldset class="youtube-cookie-fieldset youtube-cookie-source-fieldset">
              <label class="youtube-cookie-radio">
                <input
                    v-model="youtubeCookieMode"
                    type="radio"
                    value="browser"
                />
                <span class="youtube-cookie-radio-indicator" aria-hidden="true"></span>
                <span>从浏览器导入</span>
              </label>
              <label class="youtube-cookie-radio">
                <input
                    v-model="youtubeCookieMode"
                    type="radio"
                    value="file"
                />
                <span class="youtube-cookie-radio-indicator" aria-hidden="true"></span>
                <span>导入 cookies.txt</span>
              </label>
            </fieldset>

            <fieldset v-if="youtubeCookieMode !== 'file'" class="youtube-cookie-fieldset">
              <label class="youtube-cookie-field">
                <span>浏览器来源:</span>
                <CenteredSelect
                    v-model="youtubeCookieBrowser"
                    class="youtube-cookie-browser-select"
                    :options="youtubeCookieBrowserOptions"
                />
              </label>
            </fieldset>

            <fieldset v-if="youtubeCookieMode !== 'browser'" class="youtube-cookie-fieldset">
              <label class="youtube-cookie-field">
                <span>Cookie 文件</span>
                <div class="youtube-cookie-file-picker">
                  <input
                      :value="youtubeCookiesFile"
                      placeholder="选择要导入的 cookies.txt 文件路径"
                      @input="onUpdateYoutubeCookiesFile(($event.target as HTMLInputElement).value.trim())"
                  />
                  <button class="ghost-btn" type="button" @click="onPickYoutubeCookiesFile">浏览</button>
                </div>
              </label>
            </fieldset>

            <p class="bili-auth-inline-tip" :class="youtubeCookieStatusTone" :style="{ color: youtubeCookieStatusColor }">
              {{
                youtubeCookieApplying
                    ? (youtubeCookieMode === "browser"
                        ? `正在从 ${youtubeCookieBrowserProfile.trim() ? `${youtubeCookieBrowser}:${youtubeCookieBrowserProfile.trim()}` : youtubeCookieBrowser} 浏览器导入 Cookie 到本地...`
                        : "正在导入 YouTube cookies.txt 到本地...")
                    : youtubeCookieStatusMessage()
              }}
            </p>

            <div class="inline-actions youtube-cookie-source-actions">
              <button class="ghost-btn" type="button" @click="handleRefreshYoutubeAuthStatus">刷新状态</button>
              <button
                  v-if="youtubeCookiesFile"
                  class="ghost-btn"
                  type="button"
                  @click="handleOpenYoutubeCookieLocation"
              >
                打开 Cookie 位置
              </button>
              <button
                  class="primary-btn"
                  type="button"
                  :disabled="youtubeCookieApplying"
                  @click="applyYoutubeCookieSource"
              >
                {{ youtubeCookieSubmitLabel() }}
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  </Teleport>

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
