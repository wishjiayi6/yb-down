<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import logNavLogo from "../../../assets/navigation/log.png";
import projectLogo from "../../../assets/project-logo.png";
import searchNavLogo from "../../../assets/navigation/search.png";
import settingsNavLogo from "../../../assets/navigation/settings.png";
import taskNavLogo from "../../../assets/navigation/task.png";
import type { BiliAuthStatus, NavItem, ViewTab, YoutubeAuthStatus } from "../../downloader/types";
import { getAppSettings, setAppSettings } from "../../../shared/tauri/settings";
import BrandAccountSections from "./BrandAccountSections.vue";

type AccountTab = "bilibili" | "youtube";
const BRAND_HOVER_HIDE_DELAY_MS = 1000;
const BRAND_HOVER_PREVIEW_STORAGE_KEY = "video_downloader.brand_hover_preview_enabled";

const props = defineProps<{
  currentTab: ViewTab;
  navItems: NavItem[];
  downloadingCount: number;
  settingsUpdateCount: number;
  biliAuthStatus: BiliAuthStatus;
  youtubeAuthStatus: YoutubeAuthStatus;
  youtubeCookiesFile: string;
  youtubeCookieSource: "webview" | "file";
  onSwitchTab: (tab: ViewTab) => void;
  onRefreshAccountStatuses: () => void | Promise<void>;
  onOpenAccountTab: (tab: AccountTab, action?: "bili-cookie" | "youtube-cookie" | "youtube-account") => void;
  onOpenBiliQrLogin: () => void;
  onOpenBiliSmsLogin: () => void;
  onLogoutBiliAuth: () => void;
  onClearYoutubeCookies: () => void;
  onLogoutYoutubeWebviewAuth: () => void;
  onOpenYoutubeLoginPage: (target: "youtube" | "google" | "studio") => void;
}>();

const brandHoverHidden = ref(false);
const brandHoverPanelVisible = ref(false);
const brandAccountModalOpen = ref(false);
const brandHoverPreviewEnabled = ref(true);
const brandCardRef = ref<HTMLElement | null>(null);
const brandModalRef = ref<HTMLElement | null>(null);
const brandModalDragging = ref(false);
const brandModalPosition = ref({ x: 0, y: 0 });
let brandHoverHideTimer: number | null = null;
let brandModalActiveDrag: { pointerId: number; offsetX: number; offsetY: number } | null = null;

/**
 * 取消brandhoverhide。
 */
function cancelBrandHoverHide() {
  if (brandHoverHideTimer === null) return;
  window.clearTimeout(brandHoverHideTimer);
  brandHoverHideTimer = null;
}

/**
 * 判断侧边栏品牌悬浮面板是否应显示。
 */
function showBrandHoverPanel() {
  if (!brandHoverPreviewEnabled.value || brandAccountModalOpen.value) return;
  cancelBrandHoverHide();
  if (!brandHoverPanelVisible.value) {
    brandHoverPanelVisible.value = true;
    brandHoverHidden.value = false;
    void props.onRefreshAccountStatuses();
  }
}

function handleBrandHoverPreviewToggle(event: Event) {
  const target = event.target as HTMLInputElement | null;
  const enabled = Boolean(target?.checked);
  brandHoverPreviewEnabled.value = enabled;
  if (!enabled) {
    hideBrandHoverPanelImmediately();
  }
  try {
    window.localStorage.setItem(BRAND_HOVER_PREVIEW_STORAGE_KEY, enabled ? "1" : "0");
  } catch {
    // 忽略本地存储写入异常
  }
  void setAppSettings({ brandHoverPreviewEnabled: enabled }).catch(() => {
    // 忽略非 Tauri 环境或写入失败
  });
}

/**
 * 调度brandhoverpanelhide。
 */
function scheduleBrandHoverPanelHide() {
  cancelBrandHoverHide();
  brandHoverHideTimer = window.setTimeout(() => {
    brandHoverHideTimer = null;
    brandHoverPanelVisible.value = false;
    brandHoverHidden.value = false;
  }, BRAND_HOVER_HIDE_DELAY_MS);
}

/**
 * 隐藏对应的界面元素或菜单。
 */
function hideBrandHoverPanelImmediately() {
  cancelBrandHoverHide();
  brandHoverPanelVisible.value = false;
  brandHoverHidden.value = false;
}

/**
 * 点击应用 logo 时以居中弹窗形式展示登录信息。
 */
function clampBrandModalPos(nextX: number, nextY: number) {
  const el = brandModalRef.value;
  const w = el?.offsetWidth ?? 420;
  const h = el?.offsetHeight ?? 420;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}

async function centerBrandModal() {
  await nextTick();
  const el = brandModalRef.value;
  if (!el) return;
  brandModalPosition.value = clampBrandModalPos(
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}

function openBrandAccountModal() {
  hideBrandHoverPanelImmediately();
  brandAccountModalOpen.value = true;
  void centerBrandModal();
  void props.onRefreshAccountStatuses();
}

function stopBrandModalDrag() {
  brandModalDragging.value = false;
  brandModalActiveDrag = null;
}

function handleBrandModalDragMove(event: PointerEvent) {
  if (!brandModalActiveDrag || event.pointerId !== brandModalActiveDrag.pointerId) return;
  brandModalPosition.value = clampBrandModalPos(
    event.clientX - brandModalActiveDrag.offsetX,
    event.clientY - brandModalActiveDrag.offsetY
  );
}

function handleBrandModalDragEnd(event: PointerEvent) {
  if (!brandModalActiveDrag || event.pointerId !== brandModalActiveDrag.pointerId) return;
  const el = brandModalRef.value;
  if (el?.hasPointerCapture(event.pointerId)) {
    el.releasePointerCapture(event.pointerId);
  }
  stopBrandModalDrag();
}

function handleBrandModalResize() {
  if (!brandAccountModalOpen.value) return;
  brandModalPosition.value = clampBrandModalPos(brandModalPosition.value.x, brandModalPosition.value.y);
}

function startBrandModalDrag(event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, select, option, label, a, textarea")) return;
  const el = brandModalRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  brandModalActiveDrag = {
    pointerId: event.pointerId,
    offsetX: event.clientX - rect.left,
    offsetY: event.clientY - rect.top
  };
  el.setPointerCapture?.(event.pointerId);
  brandModalDragging.value = true;
  event.preventDefault();
}

function closeBrandAccountModal() {
  stopBrandModalDrag();
  brandAccountModalOpen.value = false;
}

/**
 * 处理窗口blur。
 */
function handleWindowBlur() {
  if (brandHoverPanelVisible.value) {
    hideBrandHoverPanelImmediately();
  }
}

function handleWindowKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && brandAccountModalOpen.value) {
    closeBrandAccountModal();
  }
}

/**
 * 打开账号tab。
 */
function openAccountTab(tab: AccountTab, action?: "bili-cookie" | "youtube-cookie" | "youtube-account") {
  brandHoverHidden.value = true;
  brandAccountModalOpen.value = false;
  props.onOpenAccountTab(tab, action);
}

/**
 * 打开Bilibili二维码login。
 */
function openBiliQrLogin() {
  brandHoverHidden.value = true;
  brandAccountModalOpen.value = false;
  props.onOpenBiliQrLogin();
}

/**
 * 打开Bilibili短信login。
 */
function openBiliSmsLogin() {
  brandHoverHidden.value = true;
  brandAccountModalOpen.value = false;
  props.onOpenBiliSmsLogin();
}

/**
 * 打开YouTubelogin窗口。
 */
function openYoutubeLoginWindow() {
  brandHoverHidden.value = true;
  brandAccountModalOpen.value = false;
  props.onOpenYoutubeLoginPage("google");
}

/**
 * 解析并返回navicon。
 */
function resolveNavIcon(icon: NavItem["icon"]) {
  switch (icon) {
    case "search":
      return searchNavLogo;
    case "progress":
      return taskNavLogo;
    case "settings":
      return settingsNavLogo;
    case "logs":
      return logNavLogo;
    default:
      return "";
  }
}

/**
 * 返回指定导航项需要展示的角标数量。
 */
function navBadgeCount(item: NavItem) {
  if (item.key === "progress") return props.downloadingCount;
  if (item.key === "settings") return props.settingsUpdateCount;
  return 0;
}

onMounted(() => {
  try {
    const saved = window.localStorage.getItem(BRAND_HOVER_PREVIEW_STORAGE_KEY);
    if (saved === "0" || saved === "1") {
      brandHoverPreviewEnabled.value = saved === "1";
    }
  } catch {
    // 忽略本地存储读取异常
  }
  void getAppSettings()
    .then((persisted) => {
      if (persisted && typeof persisted.brandHoverPreviewEnabled === "boolean") {
        brandHoverPreviewEnabled.value = persisted.brandHoverPreviewEnabled;
        try {
          window.localStorage.setItem(
            BRAND_HOVER_PREVIEW_STORAGE_KEY,
            persisted.brandHoverPreviewEnabled ? "1" : "0"
          );
        } catch {
          // 忽略本地存储写入异常
        }
      }
    })
    .catch(() => {
      // 忽略非 Tauri 环境读取异常
    });
  window.addEventListener("blur", handleWindowBlur);
  window.addEventListener("keydown", handleWindowKeydown);
  window.addEventListener("pointermove", handleBrandModalDragMove);
  window.addEventListener("pointerup", handleBrandModalDragEnd);
  window.addEventListener("pointercancel", handleBrandModalDragEnd);
  window.addEventListener("resize", handleBrandModalResize);
});

onBeforeUnmount(() => {
  cancelBrandHoverHide();
  stopBrandModalDrag();
  window.removeEventListener("blur", handleWindowBlur);
  window.removeEventListener("keydown", handleWindowKeydown);
  window.removeEventListener("pointermove", handleBrandModalDragMove);
  window.removeEventListener("pointerup", handleBrandModalDragEnd);
  window.removeEventListener("pointercancel", handleBrandModalDragEnd);
  window.removeEventListener("resize", handleBrandModalResize);
});
</script>

<template>
  <aside class="nav-shell">
    <div
      ref="brandCardRef"
      class="brand-card brand-card-clickable"
      aria-label="用户账号"
      title="点击打开登录信息弹窗"
      @mouseenter="showBrandHoverPanel"
      @mouseleave="scheduleBrandHoverPanelHide"
      @click="openBrandAccountModal"
    >
      <div class="brand-mark">
        <img :src="projectLogo" alt="项目 logo" class="brand-user-logo" />
      </div>
      <div
        class="brand-hover-panel"
        :class="{ visible: brandHoverPreviewEnabled && brandHoverPanelVisible && !brandAccountModalOpen, hidden: brandHoverHidden }"
        @mouseenter="showBrandHoverPanel"
        @mouseleave="scheduleBrandHoverPanelHide"
        @click.stop
      >
        <BrandAccountSections
          :bili-auth-status="props.biliAuthStatus"
          :youtube-auth-status="props.youtubeAuthStatus"
          :youtube-cookies-file="props.youtubeCookiesFile"
          :youtube-cookie-source="props.youtubeCookieSource"
          :on-open-account-tab="openAccountTab"
          :on-open-bili-qr-login="openBiliQrLogin"
          :on-open-bili-sms-login="openBiliSmsLogin"
          :on-logout-bili-auth="props.onLogoutBiliAuth"
          :on-clear-youtube-cookies="props.onClearYoutubeCookies"
          :on-logout-youtube-webview-auth="props.onLogoutYoutubeWebviewAuth"
          :on-open-youtube-login-window="openYoutubeLoginWindow"
        />
      </div>
    </div>

    <nav class="nav-list">
      <button
        v-for="item in navItems"
        :key="item.key"
        class="nav-item"
        :class="{ active: currentTab === item.key }"
        @click="onSwitchTab(item.key)"
      >
        <span class="nav-label-row">
          <span class="nav-label-group">
            <span class="nav-icon" aria-hidden="true">
              <img
                v-if="resolveNavIcon(item.icon)"
                :src="resolveNavIcon(item.icon)"
                alt=""
                class="nav-icon-image"
              />
              <span v-else-if="item.icon === 'stats'" class="nav-icon-emoji">📊</span>
            </span>
            <span class="nav-label">{{ item.label }}</span>
          </span>
          <span
            v-if="navBadgeCount(item) > 0"
            class="nav-badge"
          >
            {{ navBadgeCount(item) }}
          </span>
        </span>
        <span v-if="item.desc" class="nav-desc">{{ item.desc }}</span>
      </button>
    </nav>

    <!-- 点击应用 Logo 弹出的登录信息弹窗 -->
    <Teleport to="body">
      <div
        v-if="brandAccountModalOpen"
        class="confirm-backdrop brand-account-modal-backdrop"
        @click="closeBrandAccountModal"
      >
        <div
          ref="brandModalRef"
          class="brand-account-modal"
          :class="{ dragging: brandModalDragging }"
          :style="{ left: `${brandModalPosition.x}px`, top: `${brandModalPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-labelledby="brand-account-modal-title"
          @click.stop
        >
          <header
            class="brand-account-modal-header dialog-drag-handle"
            title="按住拖动窗口"
            @pointerdown="startBrandModalDrag"
          >
            <div class="brand-account-modal-brand">
              <img :src="projectLogo" alt="项目 logo" class="brand-account-modal-logo" />
              <strong id="brand-account-modal-title">账号登录信息</strong>
            </div>
            <button
              type="button"
              class="brand-account-modal-close"
              title="关闭"
              aria-label="关闭登录信息弹窗"
              @pointerdown.stop
              @click="closeBrandAccountModal"
            >
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </header>

          <div class="brand-account-modal-body">
            <BrandAccountSections
              :bili-auth-status="props.biliAuthStatus"
              :youtube-auth-status="props.youtubeAuthStatus"
              :youtube-cookies-file="props.youtubeCookiesFile"
              :youtube-cookie-source="props.youtubeCookieSource"
              :on-open-account-tab="openAccountTab"
              :on-open-bili-qr-login="openBiliQrLogin"
              :on-open-bili-sms-login="openBiliSmsLogin"
              :on-logout-bili-auth="props.onLogoutBiliAuth"
              :on-clear-youtube-cookies="props.onClearYoutubeCookies"
              :on-logout-youtube-webview-auth="props.onLogoutYoutubeWebviewAuth"
              :on-open-youtube-login-window="openYoutubeLoginWindow"
            />
          </div>

          <footer class="brand-account-modal-settings">
            <div class="brand-account-setting-copy">
              <strong>鼠标悬浮展示</strong>
              <span>滑过左上角应用 Logo 时自动悬浮显示登录信息</span>
            </div>
            <label class="brand-account-switch" aria-label="开启鼠标悬浮展示">
              <input
                class="brand-account-switch-input"
                type="checkbox"
                :checked="brandHoverPreviewEnabled"
                @change="handleBrandHoverPreviewToggle"
              />
              <span class="brand-account-switch-track" aria-hidden="true">
                <span class="brand-account-switch-thumb"></span>
              </span>
            </label>
          </footer>
        </div>
      </div>
    </Teleport>
  </aside>
</template>

<style scoped>
.brand-card-clickable {
  cursor: pointer;
}
</style>

<style>
.brand-account-modal-backdrop {
  z-index: 120;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
}

.brand-account-modal {
  position: fixed;
  width: min(404px, calc(100vw - 32px));
  border: 1px solid var(--panel-border, rgba(15, 23, 42, 0.08));
  border-radius: 20px;
  background: var(--panel-card-bg, #ffffff);
  color: var(--app-text);
  box-shadow:
    0 18px 46px rgba(15, 23, 42, 0.16),
    0 2px 8px rgba(15, 23, 42, 0.06);
  overflow: hidden;
  box-sizing: border-box;
}

.brand-account-modal.dragging {
  user-select: none;
}

.brand-account-modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 18px;
  border-bottom: 1px solid var(--panel-border-soft, #f1efea);
  cursor: grab;
  user-select: none;
}

.brand-account-modal.dragging .brand-account-modal-header {
  cursor: grabbing;
}

.brand-account-modal-brand {
  display: inline-flex;
  align-items: center;
  gap: 9px;
}

.brand-account-modal-logo {
  width: 22px;
  height: 22px;
  border-radius: 6px;
  object-fit: cover;
}

.brand-account-modal-brand strong {
  color: var(--heading-text);
  font-size: 15.5px;
  font-weight: 650;
  letter-spacing: 0.01em;
}

.brand-account-modal-close {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: var(--muted-text, #94a3b8);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background 0.16s ease, color 0.16s ease, transform 0.14s ease;
}

.brand-account-modal-close svg {
  width: 14px;
  height: 14px;
}

.brand-account-modal-close:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 8%, transparent);
  color: var(--heading-text, #334155);
}

.brand-account-modal-close:active {
  transform: scale(0.94);
}

.brand-account-modal-body {
  display: grid;
}

.brand-account-modal-settings {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 12px 18px;
  border-top: 1px solid var(--panel-border-soft, #f0ede7);
  background: var(--parse-panel-bg, #f8f7f4);
}

.brand-account-setting-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.brand-account-setting-copy strong {
  color: var(--heading-text, #334155);
  font-size: 13.5px;
  font-weight: 600;
  line-height: 1.3;
}

.brand-account-setting-copy span {
  color: var(--muted-text, #8c867e);
  font-size: 11.5px;
  line-height: 1.4;
}

.brand-account-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  margin: 0;
  cursor: pointer;
  flex-shrink: 0;
}

.brand-account-switch-input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
  pointer-events: none;
}

.brand-account-switch-track {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 40px;
  height: 22px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--muted-text, #a8a29e) 38%, transparent);
  transition: background 0.18s ease;
}

.brand-account-switch-input:checked + .brand-account-switch-track {
  background: #3b82f6;
}

.brand-account-switch-thumb {
  width: 16px;
  height: 16px;
  border-radius: 999px;
  background: #ffffff;
  box-shadow: 0 1px 3px rgba(15, 23, 42, 0.25);
  transform: translateX(3px);
  transition: transform 0.18s cubic-bezier(0.22, 1, 0.36, 1);
}

.brand-account-switch-input:checked + .brand-account-switch-track .brand-account-switch-thumb {
  transform: translateX(21px);
}
</style>
