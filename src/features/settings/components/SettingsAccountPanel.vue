<script setup lang="ts">
import { ref, watch } from "vue";
import type { YoutubeAuthStatus } from "../../downloader/types";
import { pickSettingsContextBindings, useSettingsPageContext } from "../context/settingsPageContext";
import SettingsBiliAuthDialogs from "./SettingsBiliAuthDialogs.vue";
import SettingsCookieDialogs from "./SettingsCookieDialogs.vue";

defineProps<{
  visible: boolean;
}>();

const props = useSettingsPageContext();
const {
  biliAuthStatus,
  onLogoutBiliAuth,
  url,
  youtubeAuthStatus,
  youtubeCookiesFile,
  youtubeWebviewSyncing
} = pickSettingsContextBindings(props, [
  "biliAuthStatus",
  "onLogoutBiliAuth",
  "url",
  "youtubeAuthStatus",
  "youtubeCookiesFile",
  "youtubeWebviewSyncing"
] as const);

type AccountTab = "bilibili" | "youtube";
const activeAccountTab = ref<AccountTab>("bilibili");
const youtubeAccountDialogOpen = ref(false);
const biliAuthDialogsRef = ref<InstanceType<typeof SettingsBiliAuthDialogs> | null>(null);
const cookieDialogsRef = ref<InstanceType<typeof SettingsCookieDialogs> | null>(null);

async function openBiliQrDialog() {
  await biliAuthDialogsRef.value?.openBiliQrDialog();
}

async function openBiliSmsDialog() {
  await biliAuthDialogsRef.value?.openBiliSmsDialog();
}

function closeBiliQrDialog() {
  biliAuthDialogsRef.value?.closeBiliQrDialog();
}

function closeBiliSmsDialog() {
  biliAuthDialogsRef.value?.closeBiliSmsDialog();
}

async function openBiliCookieDialog() {
  await cookieDialogsRef.value?.openBiliCookieDialog();
}

async function openYoutubeCookieDialog() {
  await cookieDialogsRef.value?.openYoutubeCookieDialog();
}

function openYoutubeAccountDialog() {
  youtubeAccountDialogOpen.value = true;
}

function closeYoutubeAccountDialog() {
  youtubeAccountDialogOpen.value = false;
}

function youtubeVerificationLabel(status: YoutubeAuthStatus): string {
  switch (status.verificationLevel) {
    case "account_identified":
      return "已识别账号";
    case "login_confirmed":
      return "登录态已确认";
    case "cookie_parsed":
      return "Cookie 已解析";
    default:
      return status.loggedIn ? "Cookie 可用" : "未登录";
  }
}

function youtubePrimaryLabel(status: YoutubeAuthStatus): string {
  if (status.username) {
    return status.username;
  }
  return youtubeVerificationLabel(status);
}

async function handleRefreshBiliAuthStatus() {
  cookieDialogsRef.value?.clearBiliCookieFeedback();
  await Promise.resolve(props.onRefreshBiliAuthStatus());
}

async function handleRefreshYoutubeAuthStatus() {
  cookieDialogsRef.value?.clearYoutubeCookieFeedback();
  await Promise.resolve(props.onRefreshYoutubeAuthStatus());
}

function handleSyncYoutubeWebviewCookies() {
  props.onSyncYoutubeWebviewCookies();
}

function handleOpenYoutubeLoginPage(target: "youtube" | "google" | "studio") {
  props.onOpenYoutubeLoginPage(target);
}

function handleOpenYoutubeVerificationWindow() {
  props.onOpenYoutubeVerificationWindow();
}

function youtubeCookieActionLabel() {
  return props.youtubeCookieSource === "webview" ? "退出账号" : "清除 Cookie";
}

function handleYoutubeCookieAction() {
  if (props.youtubeCookieSource === "webview") {
    props.onLogoutYoutubeWebviewAuth();
    return;
  }
  props.onClearYoutubeCookies();
}

watch(
  () => props.activeAccountTab,
  (nextTab) => {
    activeAccountTab.value = nextTab;
  },
  { immediate: true }
);

watch(
  () => props.biliCookieDialogRequestId,
  (requestId) => {
    if (requestId > 0) {
      activeAccountTab.value = "bilibili";
      void openBiliCookieDialog();
    }
  },
  { immediate: true }
);

watch(
  () => props.youtubeCookieDialogRequestId,
  (requestId) => {
    if (requestId > 0) {
      activeAccountTab.value = "youtube";
      void cookieDialogsRef.value?.openYoutubeCookieDialog({ resetToBrowser: true });
    }
  },
  { immediate: true }
);

watch(
  () => props.youtubeAccountDialogRequestId,
  (requestId) => {
    if (requestId > 0) {
      activeAccountTab.value = "youtube";
      openYoutubeAccountDialog();
    }
  }
);

watch(
  () => props.biliQrLoginRequestId,
  (requestId) => {
    if (requestId <= 0) return;
    if (props.biliLoginDialogRequestType !== "qr") return;
    activeAccountTab.value = "bilibili";
    closeBiliSmsDialog();
    void openBiliQrDialog();
  },
  { immediate: true }
);

watch(
  () => props.biliSmsLoginRequestId,
  (requestId) => {
    if (requestId <= 0) return;
    if (props.biliLoginDialogRequestType !== "sms") return;
    activeAccountTab.value = "bilibili";
    closeBiliQrDialog();
    void openBiliSmsDialog();
  },
  { immediate: true }
);

watch(
  () => props.biliAuthStatus.loggedIn,
  (loggedIn) => {
    if (!loggedIn) return;
    closeBiliQrDialog();
    closeBiliSmsDialog();
  }
);
</script>

<template>
  <div v-if="visible" class="account-settings-panel">
    <div class="settings-segmented account-subtabs" role="tablist" aria-label="账号类型">
      <button
          class="settings-segmented-option"
          :class="{ active: activeAccountTab === 'bilibili' }"
          type="button"
          role="tab"
          :aria-selected="activeAccountTab === 'bilibili'"
          @click="activeAccountTab = 'bilibili'"
      >
        B站账号
      </button>
      <button
          class="settings-segmented-option"
          :class="{ active: activeAccountTab === 'youtube' }"
          type="button"
          role="tab"
          :aria-selected="activeAccountTab === 'youtube'"
          @click="activeAccountTab = 'youtube'"
      >
        YouTube账号
      </button>
    </div>

    <template v-if="activeAccountTab === 'bilibili'">
      <div v-if="biliAuthStatus.loggedIn" class="dialog-group">
        <div class="inline-actions account-actions-row">
          <button class="ghost-btn" @click="openBiliCookieDialog">Cookie导入</button>
          <button class="ghost-btn" @click="handleRefreshBiliAuthStatus">刷新状态</button>
          <button class="ghost-btn" @click="onLogoutBiliAuth">退出登录</button>
        </div>
      </div>

      <div v-if="biliAuthStatus.loggedIn" class="account-card">
        <img
            v-if="biliAuthStatus.avatar"
            :src="biliAuthStatus.avatar"
            alt="B站头像"
            class="account-avatar"
            referrerpolicy="no-referrer"
        />
        <div class="account-meta">
          <strong>{{ biliAuthStatus.username || "已登录账号" }}</strong>
        </div>
      </div>

      <div v-if="!biliAuthStatus.loggedIn" class="dialog-group account-entry-group">
        <div class="account-entry-panel">
          <div class="account-entry-status">
            <strong>未登录B站账号</strong>
          </div>
          <div class="inline-actions account-actions-row account-entry-actions">
            <button class="primary-btn" type="button" @click="openBiliQrDialog">扫码登录</button>
            <button class="ghost-btn" type="button" @click="openBiliSmsDialog">手机验证码登录</button>
            <button class="ghost-btn" type="button" @click="openBiliCookieDialog">Cookie导入</button>
          </div>
        </div>
      </div>
    </template>

    <template v-else>
      <div class="dialog-group">
        <div class="inline-actions account-actions-row">
          <button class="ghost-btn" @click="handleRefreshYoutubeAuthStatus">刷新状态</button>
        </div>
      </div>

      <div v-if="youtubeAuthStatus.loggedIn" class="account-card">
        <img
            v-if="youtubeAuthStatus.avatar"
            :src="youtubeAuthStatus.avatar"
            alt="YouTube头像"
            class="account-avatar"
            referrerpolicy="no-referrer"
        />
        <div class="account-meta">
          <strong>{{ youtubePrimaryLabel(youtubeAuthStatus) }}</strong>
          <span>{{ youtubeVerificationLabel(youtubeAuthStatus) }}</span>
          <span v-if="youtubeAuthStatus.message">{{ youtubeAuthStatus.message }}</span>
        </div>
        <button class="ghost-btn account-card-action" type="button" @click="handleYoutubeCookieAction">
          {{ youtubeCookieActionLabel() }}
        </button>
      </div>

      <div class="dialog-group account-entry-group">
        <div class="account-entry-panel">
          <div class="account-entry-status">
            <strong>{{
                youtubeCookiesFile && (youtubeAuthStatus.loggedIn || youtubeAuthStatus.message)
                  ? "已配置本地 YouTube Cookie"
                  : "未配置 YouTube Cookie"
              }}</strong>
          </div>
          <div class="inline-actions account-actions-row account-entry-actions">
            <button class="primary-btn" type="button" @click="openYoutubeCookieDialog">选择并登录</button>
            <button
                v-if="youtubeCookiesFile && (youtubeAuthStatus.loggedIn || youtubeAuthStatus.message)"
                class="ghost-btn"
                type="button"
                @click="handleYoutubeCookieAction"
            >
              {{ youtubeCookieActionLabel() }}
            </button>
          </div>
        </div>
      </div>

      <p v-if="!youtubeAuthStatus.loggedIn && youtubeAuthStatus.message" class="bili-auth-inline-tip">
        {{ youtubeAuthStatus.message }}
      </p>
    </template>
  </div>

  <SettingsBiliAuthDialogs ref="biliAuthDialogsRef" />
  <SettingsCookieDialogs ref="cookieDialogsRef" />

  <div
      v-if="youtubeAccountDialogOpen"
      class="settings-preset-dialog-backdrop"
      @click="closeYoutubeAccountDialog"
  ></div>
  <div
      v-if="youtubeAccountDialogOpen"
      class="bili-auth-dialog-layer"
  >
    <div
        class="bili-auth-dialog bili-auth-dialog-compact"
        role="dialog"
        aria-modal="true"
        aria-label="YouTube 账号登录"
        @click.stop
    >
      <div class="bili-auth-dialog-head">
        <div>
          <p class="section-label">YouTube 账号登录</p>
          <h3>登录窗口</h3>
        </div>
        <button class="bili-auth-dialog-close" type="button" aria-label="关闭 YouTube 账号登录弹窗" @click="closeYoutubeAccountDialog">
          ×
        </button>
      </div>

      <section class="bili-auth-panel bili-auth-panel-single">
        <div class="bili-auth-form-grid">
          <p class="bili-auth-inline-tip">先打开登录窗口完成登录，再同步当前窗口的 Cookie 到本地文件。</p>
          <div class="inline-actions">
            <button
                class="primary-btn"
                type="button"
                :disabled="!url || (!url.includes('youtube.com') && !url.includes('youtu.be'))"
                @click="handleOpenYoutubeVerificationWindow"
            >
              打开当前链接验证窗口
            </button>
            <button class="ghost-btn" type="button" @click="handleOpenYoutubeLoginPage('youtube')">打开 YouTube 登录窗口</button>
            <button class="ghost-btn" type="button" @click="handleOpenYoutubeLoginPage('google')">打开 Google 登录窗口</button>
            <button class="ghost-btn" type="button" @click="handleOpenYoutubeLoginPage('studio')">打开 Studio 窗口</button>
          </div>
          <div class="inline-actions">
            <button class="primary-btn" type="button" :disabled="youtubeWebviewSyncing" @click="handleSyncYoutubeWebviewCookies">
              {{ youtubeWebviewSyncing ? "同步中..." : "同步当前登录窗口" }}
            </button>
          </div>
          <div class="inline-actions">
            <button class="ghost-btn" type="button" @click="closeYoutubeAccountDialog(); openYoutubeCookieDialog()">查看 cookie.txt 配置</button>
            <button class="ghost-btn" type="button" @click="closeYoutubeAccountDialog">关闭</button>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>
