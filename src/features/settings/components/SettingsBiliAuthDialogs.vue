<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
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
  if (!settingsCtx.biliSmsPrepare) {
    settingsCtx.onPrepareBiliSmsLogin();
  }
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
              <h3>手机验证码登录</h3>
            </div>
            <button class="bili-auth-dialog-close" type="button" aria-label="关闭手机验证码登录弹窗" @click="closeBiliSmsDialog">
              ×
            </button>
          </div>

          <section class="bili-auth-panel bili-auth-panel-sms bili-auth-panel-single">
            <div class="bili-auth-form-grid">
              <div class="bili-auth-phone-row">
                <input
                    class="bili-auth-country-code"
                    :value="biliSmsForm.countryCode"
                    placeholder="+86"
                    @input="onUpdateBiliSmsField('countryCode', ($event.target as HTMLInputElement).value.trim())"
                />
                <input
                    :value="biliSmsForm.phone"
                    placeholder="请输入手机号"
                    @input="onUpdateBiliSmsField('phone', ($event.target as HTMLInputElement).value.trim())"
                />
              </div>

              <div v-if="biliSmsPrepare" class="bili-auth-geetest-block">
                <div class="bili-auth-geetest-row">
                  <BiliGeetestCaptcha
                      :key="`${biliSmsDialogOpen}-${biliSmsPrepare.gt}-${biliSmsForm.challenge}`"
                      :gt="biliSmsPrepare.gt"
                      :challenge="biliSmsForm.challenge"
                      :on-success="({ validate, seccode }) => { onUpdateBiliSmsField('validate', validate); onUpdateBiliSmsField('seccode', seccode); onUpdateBiliSmsField('message', '极验验证已通过，请点击获取短信验证码。'); }"
                      :on-error="(message) => onUpdateBiliSmsField('message', message)"
                  />
                  <button class="ghost-btn bili-auth-refresh-btn" type="button" aria-label="刷新验证" @click="onPrepareBiliSmsLogin">
                    <svg viewBox="0 0 24 24" aria-hidden="true">
                      <path d="M20 6v5h-5" />
                      <path d="M4 18v-5h5" />
                      <path d="M18.4 9A7 7 0 0 0 6.7 6.8L4 9.3" />
                      <path d="M5.6 15a7 7 0 0 0 11.7 2.2L20 14.7" />
                    </svg>
                  </button>
                </div>
                <p class="bili-auth-inline-tip" :class="{ success: biliSmsForm.validate }">
                  {{ biliSmsForm.validate ? "极验验证已完成，可以获取验证码。" : "请先完成极验验证，再获取验证码。" }}
                </p>
              </div>
              <div v-else class="inline-actions">
                <button class="ghost-btn" type="button" @click="onPrepareBiliSmsLogin">准备极验验证</button>
              </div>

              <div class="bili-auth-code-row">
                <input
                    :value="biliSmsForm.code"
                    placeholder="请输入验证码"
                    @input="onUpdateBiliSmsField('code', ($event.target as HTMLInputElement).value.trim())"
                />
                <button
                    class="bili-auth-link-btn"
                    type="button"
                    :disabled="biliSmsForm.sending || (biliSmsForm.cooldownSeconds ?? 0) > 0 || !biliSmsForm.validate || !biliSmsForm.phone.trim()"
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

              <button
                  class="primary-btn bili-auth-submit"
                  type="button"
                  :disabled="biliSmsForm.submitting || !biliSmsForm.captchaKey || !biliSmsForm.code"
                  @click="onLoginBiliWithSms"
              >
                {{ biliSmsForm.submitting ? "登录中..." : "登录" }}
              </button>

              <p
                class="bili-auth-panel-tip"
                :class="{
                  success: biliSmsForm.message.includes('成功') || biliSmsForm.message.includes('已获取') || biliSmsForm.message.includes('已发送'),
                  error: biliSmsForm.message.includes('失败') || biliSmsForm.message.startsWith('Error:') || biliSmsForm.message.startsWith('请输入') || biliSmsForm.message.startsWith('请先')
                }"
              >
                {{ biliSmsForm.message || "短信登录前必须先完成 B 站极验，验证码发送成功后再提交登录。" }}
              </p>
            </div>
          </section>
        </div>
      </div>
    </Teleport>
</template>

