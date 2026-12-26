<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import aboutNavLogo from "../../../assets/navigation/about.png";
import logNavLogo from "../../../assets/navigation/log.png";
import projectLogo from "../../../assets/project-logo.png";
import searchNavLogo from "../../../assets/navigation/search.png";
import settingsNavLogo from "../../../assets/navigation/settings.png";
import taskNavLogo from "../../../assets/navigation/task.png";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import type { BiliAuthStatus, NavItem, ViewTab, YoutubeAuthStatus } from "../../downloader/types";

type AccountTab = "bilibili" | "youtube";
const BRAND_HOVER_HIDE_DELAY_MS = 1000;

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
const brandCardRef = ref<HTMLElement | null>(null);
let brandHoverHideTimer: number | null = null;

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
  cancelBrandHoverHide();
  if (!brandHoverPanelVisible.value) {
    brandHoverPanelVisible.value = true;
    brandHoverHidden.value = false;
    void props.onRefreshAccountStatuses();
  }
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
 * 处理窗口blur。
 */
function handleWindowBlur() {
  if (brandHoverPanelVisible.value) {
    hideBrandHoverPanelImmediately();
  }
}

/**
 * 打开账号tab。
 */
function openAccountTab(tab: AccountTab, action?: "bili-cookie" | "youtube-cookie" | "youtube-account") {
  brandHoverHidden.value = true;
  props.onOpenAccountTab(tab, action);
}

/**
 * 返回侧边栏中 B 站登录状态的提示文案。
 */
function biliStatusMessage() {
  return props.biliAuthStatus.message?.trim() || "";
}

/**
 * 判断当前 B 站登录状态是否看起来无效。
 */
function biliCookieLooksInvalid() {
  const message = biliStatusMessage();
  if (!message) return false;
  return message.includes("已失效")
    || message.includes("已过期")
    || message.includes("重新登录")
    || message.includes("未识别到有效登录态")
    || message.includes("登录校验未通过");
}

/**
 * 返回侧边栏中 B 站状态标签文案。
 */
function biliSidebarStatusLabel() {
  if (props.biliAuthStatus.loggedIn) {
    return "已登录";
  }
  if (biliCookieLooksInvalid()) {
    return "已失效";
  }
  return "未登录";
}

/**
 * 判断是否继续展示 B 站账号卡片。
 * Cookie 已失效时仍保留账号卡，方便用户手动退出并清理旧 Cookie。
 */
function showBiliAccountCard() {
  return props.biliAuthStatus.loggedIn
    || (biliCookieLooksInvalid() && props.biliAuthStatus.source !== "none");
}

/**
 * 打开Bilibili二维码login。
 */
function openBiliQrLogin() {
  brandHoverHidden.value = true;
  props.onOpenBiliQrLogin();
}

/**
 * 打开Bilibili短信login。
 */
function openBiliSmsLogin() {
  brandHoverHidden.value = true;
  props.onOpenBiliSmsLogin();
}

/**
 * 判断是否存在YouTubeCookieconfig。
 */
function hasYoutubeCookieConfig() {
  if (youtubeStatusMessage().includes("文件不存在")) {
    return false;
  }
  if (!props.youtubeAuthStatus.loggedIn
    && props.youtubeAuthStatus.source === "none"
    && !youtubeStatusMessage()) {
    return false;
  }
  return props.youtubeAuthStatus.loggedIn
    || (props.youtubeCookieSource !== "webview" && props.youtubeCookiesFile.trim().length > 0);
}

/**
 * 返回侧边栏中 YouTube 登录状态的提示文案。
 */
function youtubeStatusMessage() {
  return props.youtubeAuthStatus.message?.trim() || "";
}

/**
 * 判断当前 YouTube Cookie 状态是否看起来无效。
 */
function youtubeCookieLooksInvalid() {
  const message = youtubeStatusMessage();
  if (!message) return false;
  return message.includes("已失效")
    || message.includes("重新登录")
    || message.includes("未确认登录")
    || message.includes("未登录状态");
}

/**
 * 返回侧边栏中 YouTube 状态标签文案。
 */
function youtubeSidebarStatusLabel() {
  if (props.youtubeAuthStatus.loggedIn) {
    return "已登录";
  }
  if (youtubeCookieLooksInvalid()) {
    return "已失效";
  }
  return hasYoutubeCookieConfig() ? "已配置" : "未登录";
}

/**
 * 判断是否继续展示 YouTube 账号卡片。
 * 失效时如果还能拿到账号信息，也继续展示账号卡和清理操作。
 */
function showYoutubeAccountCard() {
  return props.youtubeAuthStatus.loggedIn
    || (youtubeCookieLooksInvalid()
      && (Boolean(props.youtubeAuthStatus.username?.trim()) || Boolean(props.youtubeAuthStatus.avatar?.trim())));
}

/**
 * 返回侧边栏中 YouTube Cookie 状态说明文本。
 */
function youtubeCookieStatusText() {
  if (props.youtubeAuthStatus.loggedIn) {
    return "Cookie 配置当前有效";
  }

  const message = youtubeStatusMessage();
  if (message) {
    return message;
  }

  return hasYoutubeCookieConfig()
    ? "已获取 Cookie，但尚未完成登录校验"
    : "当前未配置 YouTube Cookie";
}

/**
 * 返回侧边栏中 YouTube 操作按钮的文案。
 */
function youtubeCookieActionLabel() {
  return props.youtubeCookieSource === "webview" ? "退出账号" : "清除 Cookie";
}

/**
 * 将 Unix 秒级时间戳格式化为本地日期时间（YYYY-MM-DD HH:mm）。
 */
function formatLastLoginTime(timestamp?: number): string {
  if (!timestamp || !Number.isFinite(timestamp) || timestamp <= 0) {
    return "";
  }
  const date = new Date(timestamp * 1000);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/**
 * 返回 B 站上次登录时间展示文案。
 */
function biliLastLoginTimeText(): string {
  return formatLastLoginTime(props.biliAuthStatus.lastLoginAt);
}

/**
 * 返回 B 站登录方式展示文案。
 */
function biliLoginMethodText(): string {
  const source = (props.biliAuthStatus.source || "").trim().toLowerCase();
  if (!source || source === "none") return "";
  if (source === "qrcode") return "扫码登录";
  if (source === "sms") return "账号登录";
  if (source === "file") return "Cookie导入";
  if (source.startsWith("browser")) return "浏览器导入";
  return "账号登录";
}

/**
 * 返回 YouTube 上次登录时间展示文案。
 */
function youtubeLastLoginTimeText(): string {
  return formatLastLoginTime(props.youtubeAuthStatus.lastLoginAt);
}

/**
 * 返回 YouTube 登录方式展示文案。
 */
function youtubeLoginMethodText(): string {
  const source = (props.youtubeAuthStatus.source || "").trim().toLowerCase();
  if (source === "webview" || props.youtubeCookieSource === "webview") return "账号登录";
  if (source === "browser" || source.startsWith("browser:")) return "浏览器导入";
  if (source === "file") return "Cookie导入";
  return "";
}

/**
 * 返回当前 YouTube 账号的展示名称。
 */
function youtubeDisplayName() {
  return props.youtubeAuthStatus.username?.trim() || "已识别账号";
}

/**
 * 处理YouTubeCookie操作。
 */
function handleYoutubeCookieAction() {
  if (props.youtubeCookieSource === "webview") {
    props.onLogoutYoutubeWebviewAuth();
    return;
  }
  props.onClearYoutubeCookies();
}

/**
 * 打开YouTubelogin窗口。
 */
function openYoutubeLoginWindow() {
  brandHoverHidden.value = true;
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
    case "about":
      return aboutNavLogo;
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
  window.addEventListener("blur", handleWindowBlur);
});

onBeforeUnmount(() => {
  cancelBrandHoverHide();
  window.removeEventListener("blur", handleWindowBlur);
});
</script>

<template>
  <aside class="nav-shell">
    <div
      ref="brandCardRef"
      class="brand-card"
      aria-label="用户账号"
      @mouseenter="showBrandHoverPanel"
      @mouseleave="scheduleBrandHoverPanelHide"
    >
      <div class="brand-mark">
        <img :src="projectLogo" alt="项目 logo" class="brand-user-logo" />
      </div>
      <div
        class="brand-hover-panel"
        :class="{ visible: brandHoverPanelVisible, hidden: brandHoverHidden }"
        @mouseenter="showBrandHoverPanel"
        @mouseleave="scheduleBrandHoverPanelHide"
      >
        <section class="brand-hover-section">
          <div class="brand-hover-section-head">
            <div class="brand-login-title">
              <img :src="bilibiliLogo" alt="B站 logo" class="brand-login-logo" />
              <strong>B站登录</strong>
            </div>
            <span class="brand-login-status">
              状态 <span class="brand-login-status-separator">:</span><span
                class="brand-login-status-value"
                :class="biliSidebarStatusLabel() === '已登录'
                  ? 'logged-in'
                  : biliSidebarStatusLabel() === '已失效'
                    ? 'invalid'
                    : 'logged-out'"
              >{{ biliSidebarStatusLabel() }}</span>
            </span>
          </div>
          <template v-if="showBiliAccountCard()">
            <div class="brand-account-row">
              <img
                v-if="props.biliAuthStatus.avatar"
                :src="props.biliAuthStatus.avatar"
                alt="B站头像"
                class="brand-account-avatar"
                referrerpolicy="no-referrer"
              />
              <span v-else class="brand-account-avatar brand-account-avatar-placeholder">B</span>
              <span class="brand-account-name">{{ props.biliAuthStatus.username || "已登录账号" }}</span>
              <button
                type="button"
                class="brand-login-btn brand-compact-login-btn"
                @click.stop="props.onLogoutBiliAuth"
              >
                退出登录
              </button>
            </div>
            <div v-if="biliLastLoginTimeText() || biliLoginMethodText()" class="brand-account-meta-row">
              <span v-if="biliLastLoginTimeText()" class="brand-account-login-time">
                上次登录：{{ biliLastLoginTimeText() }}
              </span>
              <span v-if="biliLoginMethodText()" class="brand-account-login-method">
                登录方式：{{ biliLoginMethodText() }}
              </span>
            </div>
          </template>
          <div v-else class="brand-login-actions">
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="openBiliQrLogin"
            >
              扫码登录
            </button>
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="openBiliSmsLogin"
            >
              账号登录
            </button>
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="openAccountTab('bilibili', 'bili-cookie')"
            >
              Cookie导入
            </button>
          </div>
        </section>
        <section class="brand-hover-section">
          <div class="brand-hover-section-head">
            <div class="brand-login-title">
              <img :src="youtubeLogo" alt="YouTube logo" class="brand-login-logo" />
              <strong>YouTube 登录</strong>
            </div>
            <span class="brand-login-status">
              状态 <span class="brand-login-status-separator">:</span><span
                class="brand-login-status-value"
                :class="youtubeSidebarStatusLabel() === '已登录'
                  ? 'logged-in'
                  : youtubeSidebarStatusLabel() === '已失效'
                    ? 'invalid'
                    : hasYoutubeCookieConfig()
                      ? 'configured'
                      : 'logged-out'"
              >{{ youtubeSidebarStatusLabel() }}</span>
            </span>
          </div>
          <template v-if="showYoutubeAccountCard()">
            <div class="brand-account-row">
              <img
                v-if="props.youtubeAuthStatus.avatar"
                :src="props.youtubeAuthStatus.avatar"
                alt="YouTube头像"
                class="brand-account-avatar"
                referrerpolicy="no-referrer"
              />
              <span v-else class="brand-account-avatar brand-account-avatar-placeholder">Y</span>
              <span class="brand-account-name">{{ youtubeDisplayName() }}</span>
              <button
                type="button"
                class="brand-login-btn brand-compact-login-btn"
                @click.stop="handleYoutubeCookieAction"
              >
                {{ youtubeCookieActionLabel() }}
              </button>
            </div>
            <div v-if="youtubeLastLoginTimeText() || youtubeLoginMethodText()" class="brand-account-meta-row">
              <span v-if="youtubeLastLoginTimeText()" class="brand-account-login-time">
                上次登录：{{ youtubeLastLoginTimeText() }}
              </span>
              <span v-if="youtubeLoginMethodText()" class="brand-account-login-method">
                登录方式：{{ youtubeLoginMethodText() }}
              </span>
            </div>
          </template>
          <div v-else-if="hasYoutubeCookieConfig()" class="brand-account-row brand-youtube-cookie-row">
            <span
              class="brand-account-name"
              :class="youtubeCookieLooksInvalid() ? 'brand-youtube-cookie-invalid' : 'brand-youtube-cookie-configured'"
            >{{ youtubeCookieStatusText() }}</span>
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="handleYoutubeCookieAction"
            >
              {{ youtubeCookieActionLabel() }}
            </button>
          </div>
          <div v-else class="brand-login-actions">
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="openAccountTab('youtube', 'youtube-cookie')"
            >
              Cookie导入
            </button>
            <button
              type="button"
              class="brand-login-btn brand-compact-login-btn"
              @click.stop="openYoutubeLoginWindow"
            >
              账号登录
            </button>
          </div>
        </section>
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
  </aside>
</template>
