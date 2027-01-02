<script setup lang="ts">
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import type { BiliAuthStatus, YoutubeAuthStatus } from "../../downloader/types";

type AccountTab = "bilibili" | "youtube";

const props = defineProps<{
  biliAuthStatus: BiliAuthStatus;
  youtubeAuthStatus: YoutubeAuthStatus;
  youtubeCookiesFile: string;
  youtubeCookieSource: "webview" | "file";
  onOpenAccountTab: (tab: AccountTab, action?: "bili-cookie" | "youtube-cookie" | "youtube-account") => void;
  onOpenBiliQrLogin: () => void;
  onOpenBiliSmsLogin: () => void;
  onLogoutBiliAuth: () => void;
  onClearYoutubeCookies: () => void;
  onLogoutYoutubeWebviewAuth: () => void;
  onOpenYoutubeLoginWindow: () => void;
}>();

function biliStatusMessage() {
  return props.biliAuthStatus.message?.trim() || "";
}

function biliCookieLooksInvalid() {
  const message = biliStatusMessage();
  if (!message) return false;
  return message.includes("已失效")
    || message.includes("已过期")
    || message.includes("重新登录")
    || message.includes("未识别到有效登录态")
    || message.includes("登录校验未通过");
}

function biliSidebarStatusLabel() {
  if (props.biliAuthStatus.loggedIn) {
    return "已登录";
  }
  if (biliCookieLooksInvalid()) {
    return "已失效";
  }
  return "未登录";
}

function showBiliAccountCard() {
  return props.biliAuthStatus.loggedIn
    || (biliCookieLooksInvalid() && props.biliAuthStatus.source !== "none");
}

function youtubeStatusMessage() {
  return props.youtubeAuthStatus.message?.trim() || "";
}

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

function youtubeCookieLooksInvalid() {
  const message = youtubeStatusMessage();
  if (!message) return false;
  return message.includes("已失效")
    || message.includes("重新登录")
    || message.includes("未确认登录")
    || message.includes("未登录状态");
}

function youtubeSidebarStatusLabel() {
  if (props.youtubeAuthStatus.loggedIn) {
    return "已登录";
  }
  if (youtubeCookieLooksInvalid()) {
    return "已失效";
  }
  return hasYoutubeCookieConfig() ? "已配置" : "未登录";
}

function showYoutubeAccountCard() {
  return props.youtubeAuthStatus.loggedIn
    || (youtubeCookieLooksInvalid()
      && (Boolean(props.youtubeAuthStatus.username?.trim()) || Boolean(props.youtubeAuthStatus.avatar?.trim())));
}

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

function youtubeCookieActionLabel() {
  return props.youtubeCookieSource === "webview" ? "退出账号" : "清除 Cookie";
}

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

function biliLastLoginTimeText(): string {
  return formatLastLoginTime(props.biliAuthStatus.lastLoginAt);
}

function biliLoginMethodText(): string {
  const source = (props.biliAuthStatus.source || "").trim().toLowerCase();
  if (!source || source === "none") return "";
  if (source === "qrcode") return "扫码登录";
  if (source === "sms") return "账号登录";
  if (source === "file") return "Cookie导入";
  if (source.startsWith("browser")) return "浏览器导入";
  return "账号登录";
}

function youtubeLastLoginTimeText(): string {
  return formatLastLoginTime(props.youtubeAuthStatus.lastLoginAt);
}

function youtubeLoginMethodText(): string {
  const source = (props.youtubeAuthStatus.source || "").trim().toLowerCase();
  if (source === "webview" || props.youtubeCookieSource === "webview") return "账号登录";
  if (source === "browser" || source.startsWith("browser:")) return "浏览器导入";
  if (source === "file") return "Cookie导入";
  return "";
}

function youtubeDisplayName() {
  return props.youtubeAuthStatus.username?.trim() || "已识别账号";
}

function handleYoutubeCookieAction() {
  if (props.youtubeCookieSource === "webview") {
    props.onLogoutYoutubeWebviewAuth();
    return;
  }
  props.onClearYoutubeCookies();
}
</script>

<template>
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
        @click.stop="props.onOpenBiliQrLogin"
      >
        扫码登录
      </button>
      <button
        type="button"
        class="brand-login-btn brand-compact-login-btn"
        @click.stop="props.onOpenBiliSmsLogin"
      >
        账号登录
      </button>
      <button
        type="button"
        class="brand-login-btn brand-compact-login-btn"
        @click.stop="props.onOpenAccountTab('bilibili', 'bili-cookie')"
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
        @click.stop="props.onOpenAccountTab('youtube', 'youtube-cookie')"
      >
        Cookie导入
      </button>
      <button
        type="button"
        class="brand-login-btn brand-compact-login-btn"
        @click.stop="props.onOpenYoutubeLoginWindow"
      >
        账号登录
      </button>
    </div>
  </section>
</template>
