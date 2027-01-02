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

function biliStatusTone(): "logged-in" | "invalid" | "logged-out" {
  if (props.biliAuthStatus.loggedIn) return "logged-in";
  if (biliCookieLooksInvalid()) return "invalid";
  return "logged-out";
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

function youtubeStatusTone(): "logged-in" | "invalid" | "configured" | "logged-out" {
  if (props.youtubeAuthStatus.loggedIn) return "logged-in";
  if (youtubeCookieLooksInvalid()) return "invalid";
  if (hasYoutubeCookieConfig()) return "configured";
  return "logged-out";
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
  if (source === "file") return "Cookie 导入";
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
  if (source === "file") return "Cookie 导入";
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
  <div class="acct-cards-stack">
    <!-- B 站账号卡片 -->
    <section class="acct-card is-bili">
      <div class="acct-card-glow is-bili" aria-hidden="true"></div>

      <!-- 顶行：平台名 + 状态胶囊 -->
      <div class="acct-card-head">
        <div class="acct-platform">
          <img :src="bilibiliLogo" alt="B 站 logo" class="acct-platform-logo" />
          <strong class="acct-platform-name">B 站账号</strong>
        </div>
        <span :class="['acct-status-pill', `tone-${biliStatusTone()}`]">
          <span class="acct-status-dot" aria-hidden="true"></span>
          <span>{{ biliSidebarStatusLabel() }}</span>
        </span>
      </div>

      <!-- 中行：用户信息 + 操作按钮 -->
      <template v-if="showBiliAccountCard()">
        <div class="acct-user-row">
          <div class="acct-user-identity">
            <img
              v-if="props.biliAuthStatus.avatar"
              :src="props.biliAuthStatus.avatar"
              alt="B 站头像"
              class="acct-avatar"
              referrerpolicy="no-referrer"
            />
            <span v-else class="acct-avatar acct-avatar-placeholder is-bili">B</span>
            <span class="acct-user-name" :title="props.biliAuthStatus.username || '已登录账号'">
              {{ props.biliAuthStatus.username || "已登录账号" }}
            </span>
          </div>
          <button
            type="button"
            class="acct-btn-danger-ghost"
            @click.stop="props.onLogoutBiliAuth"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M6 2.8H4.2A1.4 1.4 0 0 0 2.8 4.2v7.6a1.4 1.4 0 0 0 1.4 1.4H6" />
              <path d="m10.5 11 2.7-3-2.7-3" />
              <path d="M13.2 8H6.5" />
            </svg>
            <span>退出登录</span>
          </button>
        </div>

        <!-- 底行：清爽元信息条（严格无下划线） -->
        <div v-if="biliLastLoginTimeText() || biliLoginMethodText()" class="acct-meta-row">
          <span v-if="biliLastLoginTimeText()" class="acct-meta-item is-time">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="7" cy="7" r="5.3" />
              <path d="M7 4.2V7l2 1.2" />
            </svg>
            <span>上次登录 {{ biliLastLoginTimeText() }}</span>
          </span>
          <span v-if="biliLoginMethodText()" class="acct-meta-item is-method">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="5.2" cy="7" r="2.3" />
              <path d="M7.5 7h4.2M10.2 7v1.8M11.7 7v1.3" />
            </svg>
            <span>{{ biliLoginMethodText() }}</span>
          </span>
        </div>
      </template>

      <!-- 未登录态 -->
      <div v-else class="acct-guest-block">
        <div class="acct-guest-hint">
          <span class="acct-avatar acct-avatar-guest" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="10" cy="7.2" r="3.2" />
              <path d="M4.2 16.2a5.8 5.8 0 0 1 11.6 0" />
            </svg>
          </span>
          <span class="acct-guest-text">暂未登录，选择下方方式绑定账号</span>
        </div>
        <div class="acct-login-actions">
          <button
            type="button"
            class="acct-btn-subtle"
            @click.stop="props.onOpenBiliQrLogin"
          >
            扫码登录
          </button>
          <button
            type="button"
            class="acct-btn-subtle"
            @click.stop="props.onOpenBiliSmsLogin"
          >
            账号登录
          </button>
          <button
            type="button"
            class="acct-btn-subtle"
            @click.stop="props.onOpenAccountTab('bilibili', 'bili-cookie')"
          >
            Cookie 导入
          </button>
        </div>
      </div>
    </section>

    <!-- YouTube 账号卡片 -->
    <section class="acct-card is-yt">
      <div class="acct-card-glow is-yt" aria-hidden="true"></div>

      <!-- 顶行：平台名 + 状态胶囊 -->
      <div class="acct-card-head">
        <div class="acct-platform">
          <img :src="youtubeLogo" alt="YouTube logo" class="acct-platform-logo" />
          <strong class="acct-platform-name">YouTube 账号</strong>
        </div>
        <span :class="['acct-status-pill', `tone-${youtubeStatusTone()}`]">
          <span class="acct-status-dot" aria-hidden="true"></span>
          <span>{{ youtubeSidebarStatusLabel() }}</span>
        </span>
      </div>

      <!-- 中行：已登录用户信息 + 操作按钮 -->
      <template v-if="showYoutubeAccountCard()">
        <div class="acct-user-row">
          <div class="acct-user-identity">
            <img
              v-if="props.youtubeAuthStatus.avatar"
              :src="props.youtubeAuthStatus.avatar"
              alt="YouTube 头像"
              class="acct-avatar"
              referrerpolicy="no-referrer"
            />
            <span v-else class="acct-avatar acct-avatar-placeholder is-yt">Y</span>
            <span class="acct-user-name" :title="youtubeDisplayName()">
              {{ youtubeDisplayName() }}
            </span>
          </div>
          <button
            type="button"
            class="acct-btn-danger-ghost"
            @click.stop="handleYoutubeCookieAction"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M3 4.5h10M6 4.5V3.3a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.2M4.5 4.5l.6 8.1a1.2 1.2 0 0 0 1.2 1.1h3.4a1.2 1.2 0 0 0 1.2-1.1l.6-8.1" />
            </svg>
            <span>{{ youtubeCookieActionLabel() }}</span>
          </button>
        </div>

        <!-- 底行：清爽元信息条（严格无下划线） -->
        <div v-if="youtubeLastLoginTimeText() || youtubeLoginMethodText()" class="acct-meta-row">
          <span v-if="youtubeLastLoginTimeText()" class="acct-meta-item is-time">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="7" cy="7" r="5.3" />
              <path d="M7 4.2V7l2 1.2" />
            </svg>
            <span>上次登录 {{ youtubeLastLoginTimeText() }}</span>
          </span>
          <span v-if="youtubeLoginMethodText()" class="acct-meta-item is-method">
            <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="5.2" cy="7" r="2.3" />
              <path d="M7.5 7h4.2M10.2 7v1.8M11.7 7v1.3" />
            </svg>
            <span>{{ youtubeLoginMethodText() }}</span>
          </span>
        </div>
      </template>

      <!-- 已配置 Cookie 但未识别头像/昵称 -->
      <div v-else-if="hasYoutubeCookieConfig()" class="acct-user-row">
        <div class="acct-user-identity">
          <span class="acct-avatar acct-avatar-placeholder is-yt">Y</span>
          <span
            class="acct-cookie-status"
            :class="{ 'is-invalid': youtubeCookieLooksInvalid() }"
            :title="youtubeCookieStatusText()"
          >
            {{ youtubeCookieStatusText() }}
          </span>
        </div>
        <button
          type="button"
          class="acct-btn-danger-ghost"
          @click.stop="handleYoutubeCookieAction"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M3 4.5h10M6 4.5V3.3a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.2M4.5 4.5l.6 8.1a1.2 1.2 0 0 0 1.2 1.1h3.4a1.2 1.2 0 0 0 1.2-1.1l.6-8.1" />
          </svg>
          <span>{{ youtubeCookieActionLabel() }}</span>
        </button>
      </div>

      <!-- 未登录态 -->
      <div v-else class="acct-guest-block">
        <div class="acct-guest-hint">
          <span class="acct-avatar acct-avatar-guest" aria-hidden="true">
            <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="10" cy="7.2" r="3.2" />
              <path d="M4.2 16.2a5.8 5.8 0 0 1 11.6 0" />
            </svg>
          </span>
          <span class="acct-guest-text">暂未登录，点击下方方式绑定账号</span>
        </div>
        <div class="acct-login-actions">
          <button
            type="button"
            class="acct-btn-subtle"
            @click.stop="props.onOpenYoutubeLoginWindow"
          >
            账号登录
          </button>
          <button
            type="button"
            class="acct-btn-subtle"
            @click.stop="props.onOpenAccountTab('youtube', 'youtube-cookie')"
          >
            Cookie 导入
          </button>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.acct-cards-stack {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 14px 16px;
}

.acct-card {
  position: relative;
  border-radius: 14px;
  padding: 13px 15px;
  background: var(--parse-panel-bg, #faf9f6);
  border: 1px solid var(--panel-border-soft, #efece6);
  overflow: hidden;
  box-sizing: border-box;
}

.acct-card-glow {
  position: absolute;
  top: -28px;
  left: -24px;
  width: 140px;
  height: 90px;
  border-radius: 999px;
  pointer-events: none;
}

.acct-card-glow.is-bili {
  background: radial-gradient(circle, rgba(0, 174, 236, 0.08) 0%, transparent 72%);
}

.acct-card-glow.is-yt {
  background: radial-gradient(circle, rgba(255, 0, 0, 0.07) 0%, transparent 72%);
}

/* 1. 卡片顶行 */
.acct-card-head {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 11px;
}

.acct-platform {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.acct-platform-logo {
  width: 20px;
  height: 20px;
  flex: 0 0 20px;
  object-fit: contain;
  display: block;
}

.acct-platform-name {
  font-size: 14px;
  font-weight: 650;
  color: var(--heading-text, #1e293b);
  line-height: 1.25;
}

.acct-status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 500;
  line-height: 1.35;
  flex-shrink: 0;
}

.acct-status-dot {
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: currentColor;
}

.acct-status-pill.tone-logged-in {
  background: color-mix(in srgb, #10b981 12%, var(--panel-surface, #ecfdf5));
  border: 1px solid color-mix(in srgb, #10b981 28%, var(--panel-border-soft, #d1fae5));
  color: color-mix(in srgb, #059669 86%, var(--heading-text, #059669));
}

.acct-status-pill.tone-logged-out {
  background: color-mix(in srgb, var(--muted-text, #64748b) 11%, var(--panel-surface, #f1f5f9));
  border: 1px solid var(--panel-border-soft, #e2e8f0);
  color: var(--muted-text, #64748b);
}

.acct-status-pill.tone-configured {
  background: color-mix(in srgb, #3b82f6 12%, var(--panel-surface, #eff6ff));
  border: 1px solid color-mix(in srgb, #3b82f6 28%, var(--panel-border-soft, #dbeafe));
  color: color-mix(in srgb, #2563eb 86%, var(--heading-text, #2563eb));
}

.acct-status-pill.tone-invalid {
  background: color-mix(in srgb, #ef4444 12%, var(--panel-surface, #fef2f2));
  border: 1px solid color-mix(in srgb, #ef4444 28%, var(--panel-border-soft, #fee2e2));
  color: color-mix(in srgb, #dc2626 86%, var(--heading-text, #dc2626));
}

/* 2. 卡片中行 */
.acct-user-row {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.acct-user-identity {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex: 1 1 auto;
}

.acct-avatar {
  width: 40px;
  height: 40px;
  flex: 0 0 40px;
  border-radius: 50%;
  border: 2px solid var(--field-bg, #ffffff);
  box-shadow: 0 2px 8px rgba(15, 23, 42, 0.08);
  object-fit: cover;
  display: block;
}

.acct-avatar-placeholder {
  display: grid;
  place-items: center;
  font-size: 15px;
  font-weight: 700;
  color: #ffffff;
}

.acct-avatar-placeholder.is-bili {
  background: linear-gradient(135deg, #00aeec 0%, #3b82f6 100%);
}

.acct-avatar-placeholder.is-yt {
  background: linear-gradient(135deg, #ef4444 0%, #f97316 100%);
}

.acct-avatar-guest {
  display: grid;
  place-items: center;
  background: color-mix(in srgb, var(--muted-text, #94a3b8) 16%, var(--panel-surface, #f1f5f9));
  color: var(--muted-text, #94a3b8);
}

.acct-avatar-guest svg {
  width: 19px;
  height: 19px;
}

.acct-user-name {
  font-size: 14px;
  font-weight: 600;
  color: var(--heading-text, #1e293b);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.acct-cookie-status {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--soft-text, var(--heading-text, #334155));
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.acct-cookie-status.is-invalid {
  color: #dc2626;
}

/* 按钮 */
.acct-btn-danger-ghost {
  height: 32px;
  padding: 0 11px;
  border-radius: 9px;
  background: var(--field-bg, #ffffff);
  border: 1px solid var(--panel-border-soft, #e5e2dc);
  color: var(--app-text, #475569);
  font-size: 12.5px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  flex-shrink: 0;
  cursor: pointer;
  transition: all 0.18s ease;
}

.acct-btn-danger-ghost svg {
  width: 14px;
  height: 14px;
  flex: 0 0 auto;
}

.acct-btn-danger-ghost:hover {
  background: color-mix(in srgb, #ef4444 10%, var(--field-bg, #fef2f2));
  border-color: color-mix(in srgb, #ef4444 35%, var(--panel-border-soft, #fecaca));
  color: #dc2626;
}

.acct-btn-danger-ghost:active {
  transform: scale(0.98);
}

/* 未登录态 */
.acct-guest-block {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.acct-guest-hint {
  display: flex;
  align-items: center;
  gap: 10px;
}

.acct-guest-text {
  font-size: 12.5px;
  color: var(--muted-text, #8c867e);
  line-height: 1.4;
}

.acct-login-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.acct-btn-subtle {
  flex: 1 1 0;
  height: 32px;
  padding: 0 10px;
  border-radius: 9px;
  font-size: 12.5px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--field-bg, #ffffff);
  border: 1px solid var(--panel-border-soft, #e5e2dc);
  color: var(--app-text, #475569);
  cursor: pointer;
  transition: all 0.18s ease;
}

.acct-btn-subtle:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 6%, var(--field-bg, #ffffff));
  border-color: var(--panel-border, #d6d3cd);
  color: var(--heading-text, #1e293b);
}

.acct-btn-subtle:active {
  transform: scale(0.98);
}

/* 3. 卡片底行（严格清除下划线） */
.acct-meta-row {
  position: relative;
  z-index: 1;
  margin-top: 11px;
  padding-top: 9px;
  border-top: 1px solid var(--panel-border-soft, #efece6);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.acct-meta-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 11.5px;
  line-height: 1.3;
  color: var(--muted-text, #8c867e);
  text-decoration: none !important;
  border-bottom: none !important;
}

.acct-meta-item.is-time {
  font-variant-numeric: tabular-nums;
}

.acct-meta-item svg {
  width: 12px;
  height: 12px;
  flex: 0 0 auto;
  opacity: 0.85;
}
</style>
