<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import {
  pickSettingsContextBindings,
  useSettingsPageContext
} from "../context/settingsPageContext";
import BiliGeetestCaptcha from "./BiliGeetestCaptcha.vue";
import LocalQrCode from "./LocalQrCode.vue";

const settingsCtx = useSettingsPageContext();
const {
  biliQrLogin,
  biliSmsPrepare,
  biliSmsForm,
  onStartBiliQrLogin,
  onCancelBiliQrLogin,
  onUpdateBiliSmsField,
  onPrepareBiliSmsLogin,
  onSendBiliSmsCode,
  onLoginBiliWithSms
} = pickSettingsContextBindings(settingsCtx, [
  "biliQrLogin",
  "biliSmsPrepare",
  "biliSmsForm",
  "onStartBiliQrLogin",
  "onCancelBiliQrLogin",
  "onUpdateBiliSmsField",
  "onPrepareBiliSmsLogin",
  "onSendBiliSmsCode",
  "onLoginBiliWithSms"
] as const);

const biliQrDialogOpen = ref(false);
const biliQrDialogRef = ref<HTMLElement | null>(null);
const biliQrDialogPosition = ref({ x: 0, y: 0 });
const biliQrDialogDragging = ref(false);

const biliSmsDialogOpen = ref(false);
const biliSmsDialogRef = ref<HTMLElement | null>(null);
const biliSmsDialogPosition = ref({ x: 0, y: 0 });
const biliSmsDialogDragging = ref(false);
const geetestRefreshSpinning = ref(false);
let geetestRefreshSpinTimer: number | null = null;

function handleRefreshGeetest() {
  geetestRefreshSpinning.value = true;
  if (geetestRefreshSpinTimer !== null) {
    window.clearTimeout(geetestRefreshSpinTimer);
  }
  geetestRefreshSpinTimer = window.setTimeout(() => {
    geetestRefreshSpinning.value = false;
    geetestRefreshSpinTimer = null;
  }, 600);
  settingsCtx.onPrepareBiliSmsLogin();
}

function handleCountryCodeInput(event: Event) {
  const raw = (event.target as HTMLInputElement).value.trim().replace(/^\+/, "");
  settingsCtx.onUpdateBiliSmsField("countryCode", raw);
}

const smsStatusBanner = computed<{ tone: "info" | "success" | "error"; text: string }>(() => {
  const raw = (biliSmsForm.value.message || "").trim();
  if (!raw) {
    return {
      tone: "info",
      text: "验证环境准备中，完成人机验证后即可获取短信验证码"
    };
  }
  if (
    raw.includes("失败")
    || raw.includes("错误")
    || raw.includes("异常")
    || raw.startsWith("Error:")
    || raw.startsWith("请输入")
    || raw.startsWith("请先")
  ) {
    return { tone: "error", text: raw };
  }
  if (raw.includes("已获取短信登录前置验证参数")) {
    return {
      tone: "info",
      text: "验证环境已就绪，请先点击上方完成人机验证"
    };
  }
  if (raw.includes("成功") || raw.includes("已通过") || raw.includes("已发送")) {
    return { tone: "success", text: raw };
  }
  return { tone: "info", text: raw };
});

const qrStatusMeta = computed<{
  kind: "loading" | "waiting" | "scanned" | "confirmed" | "expired" | "error" | "cleared";
  pillText: string;
  promoteRefresh: boolean;
}>(() => {
  const qr = biliQrLogin.value;
  const rawMessage = (qr.message || "").trim();
  if (qr.loading) {
    return {
      kind: "loading",
      pillText: "正在生成二维码...",
      promoteRefresh: false
    };
  }
  if (qr.status === "confirmed") {
    return {
      kind: "confirmed",
      pillText: rawMessage || "扫码登录成功",
      promoteRefresh: false
    };
  }
  if (qr.status === "scanned" || rawMessage.includes("已扫码")) {
    return {
      kind: "scanned",
      pillText: rawMessage || "已扫码，请在手机确认",
      promoteRefresh: false
    };
  }
  if (qr.status === "expired" || rawMessage.includes("已过期") || rawMessage.includes("失效")) {
    return {
      kind: "expired",
      pillText: rawMessage || "二维码已过期，请刷新",
      promoteRefresh: true
    };
  }
  if (rawMessage.includes("失败") || rawMessage.includes("错误") || rawMessage.includes("异常")) {
    return {
      kind: "error",
      pillText: rawMessage,
      promoteRefresh: true
    };
  }
  if (!qr.url) {
    return {
      kind: "cleared",
      pillText: rawMessage || "已清除二维码",
      promoteRefresh: true
    };
  }
  return {
    kind: "waiting",
    pillText: rawMessage || "等待扫码",
    promoteRefresh: false
  };
});

type LocalKey = "bili-qr" | "bili-sms";
let activeDrag: { key: LocalKey; pointerId: number; offsetX: number; offsetY: number } | null = null;
let activeQrMouseDrag: { offsetX: number; offsetY: number } | null = null;

function getEl(key: LocalKey) {
  return key === "bili-qr" ? biliQrDialogRef.value : biliSmsDialogRef.value;
}
function getPos(key: LocalKey) {
  return key === "bili-qr" ? biliQrDialogPosition : biliSmsDialogPosition;
}
function clampPos(key: LocalKey, nextX: number, nextY: number) {
  const el = getEl(key);
  const w = el?.offsetWidth ?? 400;
  const h = el?.offsetHeight ?? 480;
  const pad = 16;
  return {
    x: Math.min(Math.max(pad, nextX), Math.max(pad, window.innerWidth - w - pad)),
    y: Math.min(Math.max(pad, nextY), Math.max(pad, window.innerHeight - h - pad))
  };
}
async function centerDialog(key: LocalKey) {
  await nextTick();
  const el = getEl(key);
  if (!el) return;
  getPos(key).value = clampPos(
    key,
    Math.round((window.innerWidth - el.offsetWidth) / 2),
    Math.round((window.innerHeight - el.offsetHeight) / 2)
  );
}
function stopDrag() {
  biliQrDialogDragging.value = false;
  biliSmsDialogDragging.value = false;
  activeDrag = null;
}
function stopQrMouseDrag() {
  activeQrMouseDrag = null;
  biliQrDialogDragging.value = false;
}
function startDrag(key: LocalKey, event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, select, option, label, a, textarea")) return;
  const el = getEl(key);
  if (!el) return;
  const rect = el.getBoundingClientRect();
  activeDrag = { key, pointerId: event.pointerId, offsetX: event.clientX - rect.left, offsetY: event.clientY - rect.top };
  el.setPointerCapture?.(event.pointerId);
  (key === "bili-qr" ? biliQrDialogDragging : biliSmsDialogDragging).value = true;
  event.preventDefault();
}
function onPointerMove(event: PointerEvent) {
  if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
  getPos(activeDrag.key).value = clampPos(activeDrag.key, event.clientX - activeDrag.offsetX, event.clientY - activeDrag.offsetY);
}
function onPointerUp(event: PointerEvent) {
  if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
  const el = getEl(activeDrag.key);
  if (el?.hasPointerCapture(event.pointerId)) el.releasePointerCapture(event.pointerId);
  stopDrag();
}
function startQrMouseDrag(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, select, option, label, a, textarea")) return;
  const el = biliQrDialogRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  activeQrMouseDrag = { offsetX: event.clientX - rect.left, offsetY: event.clientY - rect.top };
  biliQrDialogDragging.value = true;
  event.preventDefault();
}
function onQrMouseMove(event: MouseEvent) {
  if (!activeQrMouseDrag) return;
  biliQrDialogPosition.value = clampPos("bili-qr", event.clientX - activeQrMouseDrag.offsetX, event.clientY - activeQrMouseDrag.offsetY);
}
function onResize() {
  if (biliQrDialogOpen.value) {
    biliQrDialogPosition.value = clampPos("bili-qr", biliQrDialogPosition.value.x, biliQrDialogPosition.value.y);
  }
  if (biliSmsDialogOpen.value) {
    biliSmsDialogPosition.value = clampPos("bili-sms", biliSmsDialogPosition.value.x, biliSmsDialogPosition.value.y);
  }
}

onMounted(() => {
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("pointercancel", onPointerUp);
  window.addEventListener("mousemove", onQrMouseMove);
  window.addEventListener("mouseup", stopQrMouseDrag);
  window.addEventListener("resize", onResize);
});
onBeforeUnmount(() => {
  if (geetestRefreshSpinTimer !== null) {
    window.clearTimeout(geetestRefreshSpinTimer);
    geetestRefreshSpinTimer = null;
  }
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", onPointerUp);
  window.removeEventListener("pointercancel", onPointerUp);
  window.removeEventListener("mousemove", onQrMouseMove);
  window.removeEventListener("mouseup", stopQrMouseDrag);
  window.removeEventListener("resize", onResize);
});

async function openBiliQrDialog() {
  biliSmsDialogOpen.value = false;
  biliQrDialogOpen.value = true;
  await centerDialog("bili-qr");
  if (!settingsCtx.biliQrLogin.loading) {
    settingsCtx.onStartBiliQrLogin();
  }
}

function closeBiliQrDialog() {
  biliQrDialogOpen.value = false;
  if (activeDrag?.key === "bili-qr") stopDrag();
  stopQrMouseDrag();
}

async function openBiliSmsDialog() {
  biliQrDialogOpen.value = false;
  biliSmsDialogOpen.value = true;
  await centerDialog("bili-sms");
  settingsCtx.onPrepareBiliSmsLogin();
}

function closeBiliSmsDialog() {
  biliSmsDialogOpen.value = false;
  if (activeDrag?.key === "bili-sms") stopDrag();
}

defineExpose({
  openBiliQrDialog,
  closeBiliQrDialog,
  openBiliSmsDialog,
  closeBiliSmsDialog
});
</script>

<template>
    <Teleport to="body">
      <div
        v-if="biliQrDialogOpen"
        class="qr-dialog-backdrop"
        @click="closeBiliQrDialog"
      ></div>
      <div
        v-if="biliQrDialogOpen"
        class="qr-dialog-layer"
      >
        <div
          ref="biliQrDialogRef"
          class="qr-dialog-card"
          :class="{ dragging: biliQrDialogDragging }"
          :style="{ left: `${biliQrDialogPosition.x}px`, top: `${biliQrDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          aria-label="B 站扫码登录"
          @pointermove="onPointerMove"
          @pointerup="onPointerUp"
          @pointercancel="onPointerUp"
          @click.stop
        >
          <!-- 顶部标题栏 -->
          <header
            class="qr-dialog-head dialog-drag-handle"
            @mousedown="startQrMouseDrag"
            @pointerdown="startDrag('bili-qr', $event)"
          >
            <div class="qr-dialog-head-left">
              <span class="qr-dialog-brand-badge" aria-hidden="true">
                <img :src="bilibiliLogo" alt="" />
              </span>
              <div class="qr-dialog-heading">
                <h3>B 站扫码登录</h3>
                <p>打开哔哩哔哩 App 扫一扫登录</p>
              </div>
            </div>
            <button
              class="qr-dialog-close"
              type="button"
              aria-label="关闭扫码登录弹窗"
              @mousedown.stop
              @pointerdown.stop
              @click="closeBiliQrDialog"
            >
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </header>

          <!-- 去套娃居中主体 -->
          <div class="qr-dialog-body">
            <!-- 居中正方形微取景框二维码舞台（210x210） -->
            <div class="qr-stage">
              <span class="qr-corner is-tl" aria-hidden="true"></span>
              <span class="qr-corner is-tr" aria-hidden="true"></span>
              <span class="qr-corner is-bl" aria-hidden="true"></span>
              <span class="qr-corner is-br" aria-hidden="true"></span>

              <!-- 1. 加载/刷新中 -->
              <div v-if="biliQrLogin.loading" class="qr-surface is-loading">
                <div class="qr-skeleton-grid" aria-hidden="true"></div>
                <div class="qr-loading-spinner" aria-hidden="true"></div>
                <span class="qr-loading-text">正在生成二维码…</span>
              </div>

              <!-- 2. 有二维码（纯净白底无遮挡，仅在 scanned/confirmed/expired 叠毛玻璃反馈） -->
              <div v-else-if="biliQrLogin.url" class="qr-surface is-active">
                <LocalQrCode :value="biliQrLogin.url" :size="172" />

                <!-- 已扫码待手机确认 / 登录成功 -->
                <div
                  v-if="qrStatusMeta.kind === 'scanned' || qrStatusMeta.kind === 'confirmed'"
                  class="qr-overlay"
                >
                  <span class="qr-overlay-check" aria-hidden="true">
                    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
                      <path d="m4.8 10.4 3.4 3.4 7-7.4" />
                    </svg>
                  </span>
                  <p class="qr-overlay-title">
                    {{ qrStatusMeta.kind === "confirmed" ? "登录成功" : "已扫码" }}
                  </p>
                  <p class="qr-overlay-sub">
                    {{ qrStatusMeta.kind === "confirmed" ? "正在同步账号状态" : "请在手机端确认登录" }}
                  </p>
                </div>

                <!-- 二维码已过期 -->
                <div v-else-if="qrStatusMeta.kind === 'expired'" class="qr-overlay">
                  <p class="qr-overlay-title">二维码已过期</p>
                  <button
                    type="button"
                    class="qr-overlay-refresh-btn"
                    @click="onStartBiliQrLogin"
                  >
                    点击刷新
                  </button>
                </div>
              </div>

              <!-- 3. 已清除 / 无二维码态 -->
              <div
                v-else
                class="qr-surface is-cleared"
                role="button"
                tabindex="0"
                @click="onStartBiliQrLogin"
                @keydown.enter.prevent="onStartBiliQrLogin"
              >
                <svg class="qr-cleared-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="4" y="4" width="6" height="6" rx="1.2" />
                  <rect x="14" y="4" width="6" height="6" rx="1.2" />
                  <rect x="4" y="14" width="6" height="6" rx="1.2" />
                  <path d="M14 14h2v2h-2zM18 18h2v2h-2zM14 18h2v2h-2z" />
                </svg>
                <p class="qr-cleared-title">已清除二维码</p>
                <p class="qr-cleared-sub">点击重新获取</p>
              </div>
            </div>

            <!-- 呼吸状态微胶囊 -->
            <div :class="['qr-status-pill', `kind-${qrStatusMeta.kind}`]" role="status">
              <span v-if="qrStatusMeta.kind === 'waiting'" class="qr-pulse-dot" aria-hidden="true"></span>
              <span v-else-if="qrStatusMeta.kind === 'loading'" class="qr-pill-spinner" aria-hidden="true"></span>
              <svg
                v-else-if="qrStatusMeta.kind === 'scanned' || qrStatusMeta.kind === 'confirmed'"
                class="qr-pill-icon"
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
              <span v-else class="qr-static-dot" aria-hidden="true"></span>
              <span>{{ qrStatusMeta.pillText }}</span>
            </div>

            <!-- 底部主次双按钮 -->
            <div class="qr-actions">
              <button
                type="button"
                :class="['qr-btn-refresh', { 'is-solid': qrStatusMeta.promoteRefresh }]"
                :disabled="biliQrLogin.loading"
                @click="onStartBiliQrLogin"
              >
                <svg
                  :class="['qr-btn-icon', { spinning: biliQrLogin.loading }]"
                  viewBox="0 0 18 18"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.85"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
                  <path d="M14.6 3.5v3.2h-3.2" />
                </svg>
                <span>{{ biliQrLogin.loading ? "生成中..." : "刷新二维码" }}</span>
              </button>

              <button
                type="button"
                class="qr-btn-clear"
                :disabled="!biliQrLogin.qrcodeKey"
                @click="onCancelBiliQrLogin"
              >
                <svg
                  class="qr-btn-icon"
                  viewBox="0 0 18 18"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.75"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M3.5 5h11M6.8 5V3.6a.9.9 0 0 1 .9-.9h2.6a.9.9 0 0 1 .9.9V5M5 5l.7 9a1.3 1.3 0 0 0 1.3 1.2h4a1.3 1.3 0 0 0 1.3-1.2L13 5" />
                </svg>
                <span>清除二维码</span>
              </button>
            </div>

            <!-- 底部极简微指引 -->
            <p class="qr-footer-guide">
              <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="4" y="1.8" width="6" height="10.4" rx="1.4" />
                <path d="M6.4 10h1.2" />
              </svg>
              <span>打开哔哩哔哩 App 扫一扫，登录更安全快捷</span>
            </p>
          </div>
        </div>
      </div>
    </Teleport>

    <Teleport to="body">
      <div
          v-if="biliSmsDialogOpen"
          class="settings-preset-dialog-backdrop bili-sms-dialog-backdrop"
          @click="closeBiliSmsDialog"
      ></div>
      <div
          v-if="biliSmsDialogOpen"
          class="bili-auth-dialog-layer bili-sms-dialog-layer"
      >
        <div
            ref="biliSmsDialogRef"
            class="bili-auth-dialog bili-auth-dialog-compact bili-auth-dialog-sms"
            :class="{ dragging: biliSmsDialogDragging }"
            :style="{ left: `${biliSmsDialogPosition.x}px`, top: `${biliSmsDialogPosition.y}px` }"
            role="dialog"
            aria-modal="true"
            aria-label="B站手机验证码登录"
            @pointermove="onPointerMove"
            @pointerup="onPointerUp"
            @pointercancel="onPointerUp"
            @click.stop
        >
          <div class="bili-auth-dialog-head bili-auth-dialog-sms-head dialog-drag-handle" @pointerdown="startDrag('bili-sms', $event)">
            <div class="bili-auth-dialog-sms-title">
              <span class="bili-auth-dialog-sms-badge" aria-hidden="true">
                <svg viewBox="0 0 24 24">
                  <rect x="7" y="2.5" width="10" height="19" rx="2.5" />
                  <path d="M11 18h2" />
                </svg>
              </span>
              <div class="bili-auth-dialog-sms-heading">
                <h3>手机验证码登录</h3>
                <p class="bili-auth-dialog-sms-subtitle">
                  <span class="bili-auth-dialog-sms-dot" aria-hidden="true"></span>
                  <span>哔哩哔哩账号安全登录</span>
                </p>
              </div>
            </div>
            <button class="bili-auth-dialog-close" type="button" aria-label="关闭手机验证码登录弹窗" @pointerdown.stop @click="closeBiliSmsDialog">
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M18 6 6 18" />
                <path d="m6 6 12 12" />
              </svg>
            </button>
          </div>

          <section class="bili-auth-panel bili-auth-panel-sms bili-auth-panel-single">
            <div class="bili-auth-form-grid">
              <!-- 一体式手机号组合输入框 -->
              <div class="bili-sms-phone-combo">
                <div class="bili-sms-country-wrap">
                  <span class="bili-sms-country-plus" aria-hidden="true">+</span>
                  <input
                      class="bili-auth-country-code"
                      :value="biliSmsForm.countryCode.replace(/^\+/, '')"
                      placeholder="86"
                      aria-label="国家或地区区号"
                      @input="handleCountryCodeInput"
                  />
                </div>
                <span class="bili-sms-combo-divider" aria-hidden="true"></span>
                <input
                    class="bili-sms-phone-input"
                    :value="biliSmsForm.phone"
                    placeholder="请输入手机号"
                    inputmode="tel"
                    @input="onUpdateBiliSmsField('phone', ($event.target as HTMLInputElement).value.trim())"
                />
                <button
                    v-if="biliSmsForm.phone"
                    type="button"
                    class="bili-sms-clear-btn"
                    title="清空手机号"
                    aria-label="清空手机号"
                    @click="onUpdateBiliSmsField('phone', '')"
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M18 6 6 18" />
                    <path d="m6 6 12 12" />
                  </svg>
                </button>
              </div>

              <!-- 极验（Geetest）人机验证微模块 -->
              <div v-if="biliSmsPrepare" class="bili-auth-geetest-block">
                <div class="bili-auth-geetest-row">
                  <div class="bili-auth-geetest-slot">
                    <BiliGeetestCaptcha
                        :key="`${biliSmsDialogOpen}-${biliSmsPrepare.gt}-${biliSmsForm.challenge}`"
                        :gt="biliSmsPrepare.gt"
                        :challenge="biliSmsForm.challenge"
                        :on-success="({ validate, seccode }) => { onUpdateBiliSmsField('validate', validate); onUpdateBiliSmsField('seccode', seccode); onUpdateBiliSmsField('message', '人机验证已通过，可以获取短信验证码'); }"
                        :on-error="(message) => onUpdateBiliSmsField('message', message)"
                    />
                  </div>
                  <button
                      class="bili-auth-refresh-btn"
                      :class="{ spinning: geetestRefreshSpinning }"
                      type="button"
                      title="刷新人机验证"
                      aria-label="刷新人机验证"
                      @click="handleRefreshGeetest"
                  >
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M20 6v5h-5" />
                      <path d="M4 18v-5h5" />
                      <path d="M18.4 9A7 7 0 0 0 6.7 6.8L4 9.3" />
                      <path d="M5.6 15a7 7 0 0 0 11.7 2.2L20 14.7" />
                    </svg>
                  </button>
                </div>
                <p class="bili-auth-inline-tip" :class="{ success: biliSmsForm.validate }">
                  <svg v-if="biliSmsForm.validate" class="bili-auth-inline-tip-icon" viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M20 6 9 17l-5-5" />
                  </svg>
                  <span>{{ biliSmsForm.validate ? "人机验证已通过" : "完成人机验证后即可获取短信验证码" }}</span>
                </p>
              </div>
              <div v-else class="bili-auth-geetest-block bili-auth-geetest-empty">
                <button class="ghost-btn bili-auth-prepare-btn" type="button" @click="handleRefreshGeetest">准备人机验证</button>
              </div>

              <!-- 验证码输入 + 获取验证码 -->
              <div class="bili-auth-code-row">
                <div class="bili-sms-code-field">
                  <svg class="bili-sms-code-icon" viewBox="0 0 24 24" aria-hidden="true">
                    <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
                    <path d="m9 12 2 2 4-4" />
                  </svg>
                  <input
                      class="bili-sms-code-input"
                      :value="biliSmsForm.code"
                      placeholder="请输入短信验证码"
                      inputmode="numeric"
                      @input="onUpdateBiliSmsField('code', ($event.target as HTMLInputElement).value.trim())"
                  />
                </div>
                <button
                    class="bili-auth-link-btn"
                    :class="{ 'is-cooldown': (biliSmsForm.cooldownSeconds ?? 0) > 0 }"
                    type="button"
                    :disabled="biliSmsForm.sending || (biliSmsForm.cooldownSeconds ?? 0) > 0 || !biliSmsForm.phone.trim()"
                    @click="onSendBiliSmsCode"
                >
                  {{
                    biliSmsForm.sending
                      ? "发送中..."
                      : (biliSmsForm.cooldownSeconds ?? 0) > 0
                        ? `${biliSmsForm.cooldownSeconds}s 后重发`
                        : "获取验证码"
                  }}
                </button>
              </div>

              <!-- 主登录按钮 -->
              <button
                  class="primary-btn bili-auth-submit"
                  type="button"
                  :disabled="biliSmsForm.submitting || !biliSmsForm.captchaKey || !biliSmsForm.code"
                  @click="onLoginBiliWithSms"
              >
                <span v-if="biliSmsForm.submitting" class="bili-auth-submit-spinner" aria-hidden="true"></span>
                <span>{{ biliSmsForm.submitting ? "登录中..." : "登录" }}</span>
              </button>

              <!-- 底部状态胶囊条 -->
              <div
                class="bili-auth-status-banner"
                :class="`tone-${smsStatusBanner.tone}`"
                role="status"
              >
                <svg v-if="smsStatusBanner.tone === 'success'" class="bili-auth-status-icon" viewBox="0 0 24 24" aria-hidden="true">
                  <circle cx="12" cy="12" r="9" />
                  <path d="m8.5 12.2 2.4 2.4 4.8-5.1" />
                </svg>
                <svg v-else-if="smsStatusBanner.tone === 'error'" class="bili-auth-status-icon" viewBox="0 0 24 24" aria-hidden="true">
                  <circle cx="12" cy="12" r="9" />
                  <line x1="12" y1="8" x2="12" y2="12.5" />
                  <line x1="12" y1="16" x2="12.01" y2="16" />
                </svg>
                <svg v-else class="bili-auth-status-icon" viewBox="0 0 24 24" aria-hidden="true">
                  <circle cx="12" cy="12" r="9" />
                  <line x1="12" y1="11" x2="12" y2="16" />
                  <line x1="12" y1="8" x2="12.01" y2="8" />
                </svg>
                <span>{{ smsStatusBanner.text }}</span>
              </div>
            </div>
          </section>
        </div>
      </div>
    </Teleport>
</template>

<style scoped>
/* 遮罩层：半透明压暗，不模糊后方应用 */
.qr-dialog-backdrop {
  position: fixed;
  inset: 0;
  z-index: 39;
  background: rgba(15, 23, 42, 0.28);
}

.qr-dialog-layer {
  position: fixed;
  inset: 0;
  z-index: 40;
  pointer-events: none;
}

/* 弹窗主体：紧凑 362px、不透明随全局主题变化 */
.qr-dialog-card {
  position: fixed;
  width: min(362px, calc(100vw - 32px));
  pointer-events: auto;
  display: flex;
  flex-direction: column;
  border-radius: 22px;
  background: var(--panel-card-bg, #ffffff);
  border: 1px solid var(--panel-border, rgba(15, 23, 42, 0.08));
  box-shadow:
    0 20px 50px rgba(15, 23, 42, 0.18),
    0 4px 14px rgba(15, 23, 42, 0.08);
  color: var(--app-text, #1e293b);
  overflow: hidden;
  box-sizing: border-box;
}

.qr-dialog-card.dragging {
  user-select: none;
}

/* 顶部标题栏 */
.qr-dialog-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 16px 20px 14px 22px;
  border-bottom: 1px solid var(--panel-border-soft, #f1efea);
  cursor: move;
  user-select: none;
}

.qr-dialog-head-left {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
}

.qr-dialog-brand-badge {
  width: 36px;
  height: 36px;
  flex: 0 0 36px;
  border-radius: 11px;
  background: color-mix(in srgb, #00aeec 14%, var(--panel-surface, #e6f7ff));
  color: #00aeec;
  display: grid;
  place-items: center;
}

.qr-dialog-brand-badge img {
  width: 21px;
  height: 21px;
  object-fit: contain;
  display: block;
}

.qr-dialog-heading {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.qr-dialog-heading h3 {
  margin: 0;
  font-size: 16.5px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--heading-text, #1e293b);
  letter-spacing: 0.01em;
}

.qr-dialog-heading p {
  margin: 0;
  font-size: 12px;
  line-height: 1.35;
  color: var(--muted-text, #94a3b8);
}

.qr-dialog-close {
  width: 30px;
  height: 30px;
  flex: 0 0 30px;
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

.qr-dialog-close svg {
  width: 14px;
  height: 14px;
}

.qr-dialog-close:hover {
  background: color-mix(in srgb, var(--heading-text, #1e293b) 8%, transparent);
  color: var(--heading-text, #334155);
}

.qr-dialog-close:active {
  transform: scale(0.94);
}

/* 去套娃居中主体 */
.qr-dialog-body {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 20px 24px 22px;
}

/* 居中正方形微取景框二维码舞台（210x210） */
.qr-stage {
  position: relative;
  width: 210px;
  height: 210px;
  display: grid;
  place-items: center;
}

.qr-corner {
  position: absolute;
  width: 14px;
  height: 14px;
  pointer-events: none;
  border-color: #3b82f6;
  border-style: solid;
  border-width: 0;
}

.qr-corner.is-tl {
  top: 0;
  left: 0;
  border-top-width: 2px;
  border-left-width: 2px;
  border-top-left-radius: 7px;
}

.qr-corner.is-tr {
  top: 0;
  right: 0;
  border-top-width: 2px;
  border-right-width: 2px;
  border-top-right-radius: 7px;
}

.qr-corner.is-bl {
  bottom: 0;
  left: 0;
  border-bottom-width: 2px;
  border-left-width: 2px;
  border-bottom-left-radius: 7px;
}

.qr-corner.is-br {
  bottom: 0;
  right: 0;
  border-bottom-width: 2px;
  border-right-width: 2px;
  border-bottom-right-radius: 7px;
}

/* 纯白二维码承载卡（194x194，保障暗色主题下仍 100% 识别） */
.qr-surface {
  position: relative;
  width: 194px;
  height: 194px;
  padding: 10px;
  border-radius: 16px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.qr-surface.is-active {
  background: #ffffff;
  border: 1px solid rgba(15, 23, 42, 0.08);
  box-shadow: 0 8px 24px rgba(15, 23, 42, 0.08);
}

.qr-surface.is-loading {
  background: var(--parse-panel-bg, #faf9f6);
  border: 1px solid var(--panel-border-soft, #efece6);
  gap: 10px;
}

.qr-skeleton-grid {
  position: absolute;
  inset: 14px;
  border-radius: 10px;
  background: color-mix(in srgb, var(--muted-text, #94a3b8) 12%, transparent);
  animation: qrPulseBg 1.5s ease-in-out infinite;
}

.qr-loading-spinner {
  position: relative;
  z-index: 1;
  width: 24px;
  height: 24px;
  border-radius: 999px;
  border: 2.5px solid rgba(59, 130, 246, 0.22);
  border-top-color: #3b82f6;
  animation: qrSpin 0.8s linear infinite;
}

.qr-loading-text {
  position: relative;
  z-index: 1;
  font-size: 12px;
  color: var(--muted-text, #64748b);
}

.qr-surface.is-cleared {
  background: var(--parse-panel-bg, #faf9f6);
  border: 1.5px dashed var(--panel-border, #ddd9d0);
  gap: 4px;
  cursor: pointer;
  transition: background 0.18s ease, border-color 0.18s ease;
}

.qr-surface.is-cleared:hover {
  background: color-mix(in srgb, #3b82f6 8%, var(--parse-panel-bg, #eff6ff));
  border-color: color-mix(in srgb, #3b82f6 48%, var(--panel-border, #93c5fd));
}

.qr-cleared-icon {
  width: 34px;
  height: 34px;
  margin-bottom: 4px;
  color: var(--muted-text, #94a3b8);
  opacity: 0.72;
}

.qr-cleared-title {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--heading-text, #475569);
}

.qr-cleared-sub {
  margin: 0;
  font-size: 11.5px;
  color: var(--muted-text, #94a3b8);
}

/* 扫码后 / 过期态毛玻璃反馈层（仅在非待扫码时显示） */
.qr-overlay {
  position: absolute;
  inset: 0;
  background: rgba(255, 255, 255, 0.92);
  -webkit-backdrop-filter: blur(4px);
  backdrop-filter: blur(4px);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 14px;
  text-align: center;
}

.qr-overlay-check {
  width: 40px;
  height: 40px;
  border-radius: 999px;
  background: #10b981;
  color: #ffffff;
  display: grid;
  place-items: center;
  box-shadow: 0 6px 16px rgba(16, 185, 129, 0.3);
}

.qr-overlay-check svg {
  width: 20px;
  height: 20px;
}

.qr-overlay-title {
  margin: 0;
  font-size: 14px;
  font-weight: 650;
  color: #1e293b;
}

.qr-overlay-sub {
  margin: 0;
  font-size: 12px;
  color: #64748b;
}

.qr-overlay-refresh-btn {
  margin-top: 4px;
  height: 30px;
  padding: 0 14px;
  border: none;
  border-radius: 999px;
  background: linear-gradient(135deg, #2563eb 0%, #3b82f6 100%);
  color: #ffffff;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  box-shadow: 0 4px 12px rgba(37, 99, 235, 0.28);
  transition: transform 0.15s ease, filter 0.15s ease;
}

.qr-overlay-refresh-btn:hover {
  filter: brightness(1.06);
  transform: translateY(-1px);
}

/* 呼吸状态微胶囊 */
.qr-status-pill {
  margin-top: 16px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 5px 14px;
  border-radius: 999px;
  font-size: 12.5px;
  font-weight: 500;
  line-height: 1.3;
  max-width: 100%;
  text-align: center;
}

.qr-status-pill.kind-waiting,
.qr-status-pill.kind-loading {
  background: color-mix(in srgb, #3b82f6 12%, var(--panel-surface, #eff6ff));
  border: 1px solid color-mix(in srgb, #3b82f6 24%, var(--panel-border-soft, #dbeafe));
  color: color-mix(in srgb, #2563eb 86%, var(--heading-text, #2563eb));
}

.qr-status-pill.kind-scanned,
.qr-status-pill.kind-confirmed {
  background: color-mix(in srgb, #10b981 12%, var(--panel-surface, #ecfdf5));
  border: 1px solid color-mix(in srgb, #10b981 26%, var(--panel-border-soft, #d1fae5));
  color: color-mix(in srgb, #059669 86%, var(--heading-text, #059669));
}

.qr-status-pill.kind-expired {
  background: color-mix(in srgb, #f59e0b 12%, var(--panel-surface, #fffbeb));
  border: 1px solid color-mix(in srgb, #f59e0b 28%, var(--panel-border-soft, #fde68a));
  color: color-mix(in srgb, #d97706 84%, var(--heading-text, #b45309));
}

.qr-status-pill.kind-error {
  background: color-mix(in srgb, #ef4444 12%, var(--panel-surface, #fef2f2));
  border: 1px solid color-mix(in srgb, #ef4444 28%, var(--panel-border-soft, #fee2e2));
  color: color-mix(in srgb, #dc2626 86%, var(--heading-text, #dc2626));
}

.qr-status-pill.kind-cleared {
  background: var(--parse-panel-bg, #f4f2ed);
  border: 1px solid var(--panel-border-soft, #e5e2dc);
  color: var(--muted-text, #64748b);
}

.qr-pulse-dot {
  position: relative;
  width: 7px;
  height: 7px;
  flex: 0 0 7px;
  border-radius: 999px;
  background: #2563eb;
}

.qr-pulse-dot::after {
  content: "";
  position: absolute;
  inset: -3px;
  border-radius: 999px;
  background: rgba(37, 99, 235, 0.35);
  animation: qrDotPulse 1.8s ease-out infinite;
}

.qr-static-dot {
  width: 6px;
  height: 6px;
  flex: 0 0 6px;
  border-radius: 999px;
  background: currentColor;
}

.qr-pill-icon {
  width: 14px;
  height: 14px;
  flex: 0 0 14px;
}

.qr-pill-spinner {
  width: 12px;
  height: 12px;
  flex: 0 0 12px;
  border-radius: 999px;
  border: 2px solid color-mix(in srgb, currentColor 25%, transparent);
  border-top-color: currentColor;
  animation: qrSpin 0.8s linear infinite;
}

/* 底部主次双按钮 */
.qr-actions {
  width: 100%;
  margin-top: 18px;
  display: flex;
  align-items: center;
  gap: 10px;
}

.qr-btn-refresh,
.qr-btn-clear {
  height: 38px;
  padding: 0 12px;
  border-radius: 10px;
  font-size: 13px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  cursor: pointer;
  transition: all 0.18s ease;
}

.qr-btn-refresh {
  flex: 1.2 1 0;
  border: none;
  background: linear-gradient(135deg, #2563eb 0%, #3b82f6 100%);
  color: #ffffff;
  box-shadow: 0 6px 16px rgba(37, 99, 235, 0.22);
}

.qr-btn-refresh:hover:not(:disabled) {
  transform: translateY(-1px);
  box-shadow: 0 10px 22px rgba(37, 99, 235, 0.3);
  filter: brightness(1.04);
}

.qr-btn-refresh.is-solid {
  border: none;
  background: linear-gradient(135deg, #2563eb 0%, #3b82f6 100%);
  color: #ffffff;
  box-shadow: 0 6px 16px rgba(37, 99, 235, 0.22);
}

.qr-btn-refresh.is-solid:hover:not(:disabled) {
  filter: brightness(1.04);
  transform: translateY(-1px);
  box-shadow: 0 10px 22px rgba(37, 99, 235, 0.3);
}

.qr-btn-clear {
  flex: 0.9 1 0;
  background: var(--ghost-btn-bg, var(--parse-panel-bg, #f8f7f4));
  border: 1px solid var(--ghost-btn-border, var(--panel-border-soft, #eae6df));
  color: var(--muted-text, #64748b);
}

.qr-btn-clear:hover:not(:disabled) {
  background: color-mix(in srgb, #ef4444 10%, var(--panel-surface, #fef2f2));
  border-color: color-mix(in srgb, #ef4444 35%, var(--panel-border-soft, #fecaca));
  color: #dc2626;
}

.qr-btn-refresh:active:not(:disabled),
.qr-btn-clear:active:not(:disabled) {
  transform: scale(0.98);
}

.qr-btn-refresh:disabled,
.qr-btn-clear:disabled {
  opacity: 0.48;
  cursor: not-allowed;
  transform: none;
  box-shadow: none;
}

.qr-btn-icon {
  width: 14px;
  height: 14px;
  flex: 0 0 auto;
}

.qr-btn-icon.spinning {
  animation: qrSpin 0.8s linear infinite;
}

/* 底部极简微指引 */
.qr-footer-guide {
  margin: 14px 0 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  font-size: 11.5px;
  line-height: 1.4;
  color: var(--muted-text, #94a3b8);
}

.qr-footer-guide svg {
  width: 12px;
  height: 12px;
  flex: 0 0 auto;
  opacity: 0.85;
}

@keyframes qrSpin {
  to {
    transform: rotate(360deg);
  }
}

@keyframes qrPulseBg {
  0%, 100% {
    opacity: 0.55;
  }
  50% {
    opacity: 0.95;
  }
}

@keyframes qrDotPulse {
  0% {
    transform: scale(0.8);
    opacity: 0.8;
  }
  100% {
    transform: scale(2.1);
    opacity: 0;
  }
}
</style>

