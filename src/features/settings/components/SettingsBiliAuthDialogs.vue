<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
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
  if (!settingsCtx.biliQrLogin.url && !settingsCtx.biliQrLogin.loading) {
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
          class="settings-preset-dialog-backdrop bili-qr-dialog-backdrop"
          @click="closeBiliQrDialog"
      ></div>
      <div
          v-if="biliQrDialogOpen"
          class="bili-auth-dialog-layer bili-qr-dialog-layer"
      >
        <div
            ref="biliQrDialogRef"
            class="bili-auth-dialog bili-auth-dialog-qr"
            :class="{ dragging: biliQrDialogDragging }"
            :style="{ left: `${biliQrDialogPosition.x}px`, top: `${biliQrDialogPosition.y}px` }"
            role="dialog"
            aria-modal="true"
            aria-label="B站扫码登录"
            @mousedown="startQrMouseDrag"
            @pointerdown="startDrag('bili-qr', $event)"
            @pointermove="onPointerMove"
            @pointerup="onPointerUp"
            @pointercancel="onPointerUp"
            @click.stop
        >
          <div class="bili-auth-dialog-head dialog-drag-handle">
            <div>
              <p class="section-label bili-qr-kicker">B站账号登录</p>
              <h3>扫码登录</h3>
            </div>
            <button class="bili-auth-dialog-close" type="button" aria-label="关闭扫码登录弹窗" @click="closeBiliQrDialog">
              ×
            </button>
          </div>

          <section class="bili-auth-panel bili-auth-panel-qr bili-auth-panel-single">
            <div class="bili-auth-qr-box">
              <div v-if="biliQrLogin.url" class="bili-auth-qr-code">
                <LocalQrCode :value="biliQrLogin.url" :size="150" />
              </div>
              <div v-else class="bili-auth-qr-empty">
                {{ biliQrLogin.loading ? "二维码生成中..." : "点击下方按钮生成二维码" }}
              </div>
            </div>
            <p class="bili-auth-panel-tip">{{ biliQrLogin.message || "请使用哔哩哔哩 App 扫码并确认登录" }}</p>
            <div class="inline-actions bili-auth-panel-actions">
              <button class="ghost-btn" type="button" :disabled="biliQrLogin.loading" @click="onStartBiliQrLogin">
                {{ biliQrLogin.loading ? "生成中..." : "刷新二维码" }}
              </button>
              <button class="ghost-btn" type="button" :disabled="!biliQrLogin.qrcodeKey" @click="onCancelBiliQrLogin">
                清除二维码
              </button>
            </div>
          </section>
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

