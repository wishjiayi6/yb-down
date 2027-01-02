<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { probeBiliCdnHosts, type BiliCdnProbeResult } from "../../../shared/tauri/settings";
import type { BiliCdnMode, ProxyMode } from "../../downloader/types";
import { useSettingsPageContext } from "../context/settingsPageContext";
import { biliCommercialCdnOptions, type BiliCommercialCdnProvider } from "./settingsPageOptions";
import tencentCloudLogo from "../../../assets/cdn/tencent-cloud.svg";
import aliyunLogo from "../../../assets/cdn/aliyun.svg";
import huaweiCloudLogo from "../../../assets/cdn/huawei-cloud.svg";
import baiduCloudLogo from "../../../assets/cdn/baidu-cloud.svg";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import akamaiLogo from "../../../assets/cdn/akamai.svg";

const commercialCdnProviderLogos: Record<BiliCommercialCdnProvider, { src: string; alt: string }> = {
  tencent: { src: tencentCloudLogo, alt: "腾讯云" },
  aliyun: { src: aliyunLogo, alt: "阿里云" },
  huawei: { src: huaweiCloudLogo, alt: "华为云" },
  baidu: { src: baiduCloudLogo, alt: "百度智能云" },
  bilibili: { src: bilibiliLogo, alt: "B站" },
  akamai: { src: akamaiLogo, alt: "Akamai" }
};

const props = useSettingsPageContext();

const proxyDialogOpen = ref(false);
const proxyDialogMode = ref<Extract<ProxyMode, "https" | "socket">>("https");
const proxyDialogDraft = ref({
  address: "",
  port: "",
  username: "",
  password: ""
});
const proxyDialogFeedback = ref("");
const proxyDialogFeedbackTone = ref<"success" | "error">("error");
const proxyPasswordVisible = ref(false);
const proxyAuthEnabled = ref(false);
const proxyFillingSystem = ref(false);
const proxyDialogRef = ref<HTMLElement | null>(null);
const proxyDialogPosition = ref({ x: 0, y: 0 });
const proxyDialogDragging = ref(false);

const cdnDialogOpen = ref(false);
const cdnDialogMode = ref<"commercial" | "custom">("commercial");
const cdnDialogCommercialDraft = ref("upos-sz-mirrorcos.bilivideo.com");
const cdnDialogCustomDraft = ref("");
const cdnDialogFeedback = ref("");
const cdnDialogFeedbackTone = ref<"error" | "success">("error");
const cdnProbingCommercial = ref(false);
const cdnProbingCustom = ref(false);
let cdnCommercialProbeSeq = 0;
let cdnCustomProbeSeq = 0;
const cdnProbeResults = ref<Record<string, BiliCdnProbeResult>>({});
const cdnDialogRef = ref<HTMLElement | null>(null);
const cdnDialogPosition = ref({ x: 0, y: 0 });
const cdnDialogDragging = ref(false);

type LocalKey = "proxy" | "cdn";
let activeDrag: { key: LocalKey; pointerId: number; offsetX: number; offsetY: number } | null = null;

function getEl(key: LocalKey) {
  return key === "proxy" ? proxyDialogRef.value : cdnDialogRef.value;
}
function getPos(key: LocalKey) {
  return key === "proxy" ? proxyDialogPosition : cdnDialogPosition;
}
function clampPos(key: LocalKey, nextX: number, nextY: number) {
  const el = getEl(key);
  const w = el?.offsetWidth ?? 420;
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
  proxyDialogDragging.value = false;
  cdnDialogDragging.value = false;
  activeDrag = null;
}
function stopDragForKey(key: LocalKey) {
  if (activeDrag?.key === key) stopDrag();
}
function startDrag(key: LocalKey, event: PointerEvent) {
  const target = event.target as HTMLElement | null;
  if (!target || target.closest("button, input, select, option, label, a, textarea")) return;
  const el = getEl(key);
  if (!el) return;
  const rect = el.getBoundingClientRect();
  activeDrag = { key, pointerId: event.pointerId, offsetX: event.clientX - rect.left, offsetY: event.clientY - rect.top };
  el.setPointerCapture?.(event.pointerId);
  (key === "proxy" ? proxyDialogDragging : cdnDialogDragging).value = true;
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
function onResize() {
  if (proxyDialogOpen.value) {
    proxyDialogPosition.value = clampPos("proxy", proxyDialogPosition.value.x, proxyDialogPosition.value.y);
  }
  if (cdnDialogOpen.value) {
    cdnDialogPosition.value = clampPos("cdn", cdnDialogPosition.value.x, cdnDialogPosition.value.y);
  }
}

onMounted(() => {
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("pointercancel", onPointerUp);
  window.addEventListener("resize", onResize);
});
onBeforeUnmount(() => {
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", onPointerUp);
  window.removeEventListener("pointercancel", onPointerUp);
  window.removeEventListener("resize", onResize);
});

/**
 * 同步代理设置弹窗草稿。
 */
function syncProxyDialogDraft() {
  const isSocketMode = proxyDialogMode.value === "socket";
  proxyDialogDraft.value = {
    address: isSocketMode ? props.socketProxyAddress : props.httpsProxyAddress,
    port: isSocketMode ? props.socketProxyPort : props.httpsProxyPort,
    username: isSocketMode ? props.socketProxyUsername : props.httpsProxyUsername,
    password: isSocketMode ? props.socketProxyPassword : props.httpsProxyPassword
  };
  proxyDialogFeedback.value = "";
  proxyDialogFeedbackTone.value = "error";
  proxyPasswordVisible.value = false;
  proxyAuthEnabled.value = Boolean(
    proxyDialogDraft.value.username.trim() || proxyDialogDraft.value.password
  );
}

async function openProxyDialog(mode: ProxyMode = props.proxyMode) {
  if (mode !== "https" && mode !== "socket") {
    proxyDialogOpen.value = false;
    return;
  }

  proxyDialogMode.value = mode;
  syncProxyDialogDraft();
  proxyDialogOpen.value = true;
  await centerDialog("proxy");
}

/**
 * 关闭代理设置弹窗。
 */
function closeProxyDialog() {
  proxyDialogOpen.value = false;
  proxyDialogFeedback.value = "";
  proxyDialogFeedbackTone.value = "error";
  stopDragForKey("proxy");
}

/**
 * 处理代理模式选择。
 */
function handleProxyModeSelect(value: ProxyMode) {
  if (value === "https" || value === "socket") {
    void openProxyDialog(value);
    return;
  }

  props.onUpdateProxyMode(value);
  closeProxyDialog();
}

const activeBiliCdnSummary = computed(() => {
  if (props.biliCdnMode === "commercial") {
    const matched = biliCommercialCdnOptions.find((item) => item.value === props.biliCommercialCdnHost);
    return matched ? matched.label : props.biliCommercialCdnHost;
  }
  if (props.biliCdnMode === "custom") {
    return props.biliCustomCdnHost.trim();
  }
  return "";
});

const sortedCommercialCdnOptions = computed(() => {
  return biliCommercialCdnOptions
    .map((option, index) => ({ option, index, result: cdnProbeResults.value[option.value] }))
    .sort((a, b) => {
      const aReachable = Boolean(a.result?.reachable && typeof a.result.latencyMs === "number");
      const bReachable = Boolean(b.result?.reachable && typeof b.result.latencyMs === "number");
      if (aReachable && bReachable) {
        const diff = (a.result!.latencyMs as number) - (b.result!.latencyMs as number);
        return diff !== 0 ? diff : a.index - b.index;
      }
      if (aReachable !== bReachable) {
        return aReachable ? -1 : 1;
      }
      const aUnprobed = !a.result;
      const bUnprobed = !b.result;
      if (aUnprobed !== bUnprobed) {
        return aUnprobed ? -1 : 1;
      }
      return a.index - b.index;
    })
    .map((entry) => entry.option);
});

const selectedCommercialCdnLabel = computed(() => {
  const matched = biliCommercialCdnOptions.find((item) => item.value === cdnDialogCommercialDraft.value);
  return matched ? matched.label : cdnDialogCommercialDraft.value;
});

function cdnLatencyToneClass(result?: BiliCdnProbeResult) {
  if (!result) return "is-idle";
  if (!result.reachable || typeof result.latencyMs !== "number") return "is-slow";
  if (result.latencyMs < 60) return "is-fast";
  if (result.latencyMs <= 150) return "is-medium";
  return "is-slow";
}

function cdnLatencyLabel(result?: BiliCdnProbeResult) {
  if (!result) return "未测速";
  if (!result.reachable || typeof result.latencyMs !== "number") {
    return result.error || "不可达";
  }
  return `${result.latencyMs} ms`;
}

async function handleProbeCommercialCdns() {
  if (cdnProbingCommercial.value) return;
  const seq = ++cdnCommercialProbeSeq;
  cdnProbingCommercial.value = true;
  if (cdnDialogMode.value === "commercial") {
    cdnDialogFeedback.value = "";
  }
  try {
    const results = await probeBiliCdnHosts(biliCommercialCdnOptions.map((item) => item.value));
    if (seq !== cdnCommercialProbeSeq) return;
    const nextMap: Record<string, BiliCdnProbeResult> = { ...cdnProbeResults.value };
    for (const item of results) {
      nextMap[item.host] = item;
    }
    cdnProbeResults.value = nextMap;
  } catch (err) {
    if (seq === cdnCommercialProbeSeq && cdnDialogOpen.value && cdnDialogMode.value === "commercial") {
      cdnDialogFeedbackTone.value = "error";
      cdnDialogFeedback.value = err instanceof Error ? err.message : String(err);
    }
  } finally {
    if (seq === cdnCommercialProbeSeq) {
      cdnProbingCommercial.value = false;
    }
  }
}

async function handleProbeCustomCdn() {
  if (cdnProbingCustom.value) return;
  const host = cdnDialogCustomDraft.value.trim();
  if (!host) {
    cdnDialogFeedbackTone.value = "error";
    cdnDialogFeedback.value = "请先输入自定义 CDN 域名";
    return;
  }
  const seq = ++cdnCustomProbeSeq;
  cdnProbingCustom.value = true;
  cdnDialogFeedback.value = "";
  try {
    const [result] = await probeBiliCdnHosts([host]);
    if (seq !== cdnCustomProbeSeq || !cdnDialogOpen.value || cdnDialogMode.value !== "custom") {
      return;
    }
    if (result?.reachable && typeof result.latencyMs === "number") {
      cdnDialogFeedbackTone.value = "success";
      cdnDialogFeedback.value = `连通正常，延迟 ${result.latencyMs} ms`;
    } else {
      cdnDialogFeedbackTone.value = "error";
      cdnDialogFeedback.value = result?.error || "节点无法连接";
    }
  } catch (err) {
    if (seq === cdnCustomProbeSeq && cdnDialogOpen.value && cdnDialogMode.value === "custom") {
      cdnDialogFeedbackTone.value = "error";
      cdnDialogFeedback.value = err instanceof Error ? err.message : String(err);
    }
  } finally {
    if (seq === cdnCustomProbeSeq) {
      cdnProbingCustom.value = false;
    }
  }
}

/**
 * 打开 B 站 CDN 设置弹窗。
 */
async function openCdnDialog(mode: "commercial" | "custom") {
  cdnDialogMode.value = mode;
  cdnDialogCommercialDraft.value = props.biliCommercialCdnHost || "upos-sz-mirrorcos.bilivideo.com";
  cdnDialogCustomDraft.value = props.biliCustomCdnHost || "";
  cdnDialogFeedback.value = "";
  cdnDialogFeedbackTone.value = "error";
  cdnDialogOpen.value = true;
  await centerDialog("cdn");
  if (mode === "commercial") {
    void handleProbeCommercialCdns();
  }
}

/**
 * 关闭 B 站 CDN 设置弹窗。
 */
function closeCdnDialog() {
  cdnDialogOpen.value = false;
  cdnDialogFeedback.value = "";
  stopDragForKey("cdn");
}

/**
 * 处理 B 站 CDN 模式切换。
 */
function handleBiliCdnModeSelect(value: BiliCdnMode) {
  if (value === "commercial" || value === "custom") {
    void openCdnDialog(value);
    return;
  }

  props.onUpdateBiliCdnMode("default");
  closeCdnDialog();
}

/**
 * 确认保存 B 站 CDN 设置弹窗内容。
 */
function handleCdnDialogConfirm() {
  if (cdnDialogMode.value === "commercial") {
    const selected = cdnDialogCommercialDraft.value.trim();
    if (!selected) {
      cdnDialogFeedback.value = "请选择一个商业 CDN 节点";
      return;
    }
    props.onUpdateBiliCommercialCdnHost(selected);
    props.onUpdateBiliCdnMode("commercial");
    closeCdnDialog();
    return;
  }

  const rawCustomHost = cdnDialogCustomDraft.value.trim();
  if (!rawCustomHost) {
    cdnDialogFeedbackTone.value = "error";
    cdnDialogFeedback.value = "请填写自定义 CDN 域名";
    return;
  }
  if (/\s/.test(rawCustomHost)) {
    cdnDialogFeedbackTone.value = "error";
    cdnDialogFeedback.value = "自定义 CDN 域名不能包含空格";
    return;
  }
  let normalizedCustomHost = "";
  try {
    const withScheme = rawCustomHost.includes("://") ? rawCustomHost : `https://${rawCustomHost}`;
    const parsed = new URL(withScheme);
    const hostname = parsed.hostname.trim().toLowerCase();
    if (!hostname || (parsed.pathname && parsed.pathname !== "/")) {
      throw new Error("invalid");
    }
    normalizedCustomHost = parsed.port ? `${hostname}:${parsed.port}` : hostname;
  } catch {
    cdnDialogFeedbackTone.value = "error";
    cdnDialogFeedback.value = "自定义 CDN 域名格式无效，请填写纯域名（如 upos-sz-mirrorcos.bilivideo.com）";
    return;
  }
  props.onUpdateBiliCustomCdnHost(normalizedCustomHost);
  props.onUpdateBiliCdnMode("custom");
  closeCdnDialog();
}

/**
 * 处理代理字段更新。
 */
function handleProxyFieldUpdate(field: "address" | "port" | "username" | "password", value: string) {
  switch (field) {
    case "address":
      proxyDialogDraft.value.address = value;
      break;
    case "port":
      proxyDialogDraft.value.port = value;
      break;
    case "username":
      proxyDialogDraft.value.username = value;
      break;
    case "password":
      proxyDialogDraft.value.password = value;
      break;
  }
}

async function handleProxyDialogConfirm() {
  let address = proxyDialogDraft.value.address
    .trim()
    .replace(/^(https?|socks5h?|socks):\/\//i, "")
    .replace(/\/+$/, "")
    .trim();
  let port = proxyDialogDraft.value.port.trim();

  // 若用户在地址栏直接粘贴了 `host:port`（非裸 IPv6）且端口栏为空，自动拆分
  if (!port && address.includes(":") && address.indexOf(":") === address.lastIndexOf(":")) {
    const [splitHost, splitPort] = address.split(":");
    if (splitHost?.trim() && /^\d+$/.test(splitPort?.trim() ?? "")) {
      address = splitHost.trim();
      port = splitPort.trim();
    }
  }

  if (!address) {
    proxyDialogFeedbackTone.value = "error";
    proxyDialogFeedback.value = "请填写代理地址";
    return;
  }
  if (/[\s/?#]/.test(address)) {
    proxyDialogFeedbackTone.value = "error";
    proxyDialogFeedback.value = "代理地址格式无效，请仅填写主机名或 IP（不含路径或空格）";
    return;
  }
  const portNum = Number(port);
  if (!/^\d+$/.test(port) || !Number.isInteger(portNum) || portNum < 1 || portNum > 65535) {
    proxyDialogFeedbackTone.value = "error";
    proxyDialogFeedback.value = "请填写有效端口（1-65535）";
    return;
  }

  props.onUpdateProxyField(proxyDialogMode.value, "address", address);
  props.onUpdateProxyField(proxyDialogMode.value, "port", String(portNum));
  props.onUpdateProxyField(
    proxyDialogMode.value,
    "username",
    proxyAuthEnabled.value ? proxyDialogDraft.value.username.trim() : ""
  );
  props.onUpdateProxyField(
    proxyDialogMode.value,
    "password",
    proxyAuthEnabled.value ? proxyDialogDraft.value.password : ""
  );
  props.onUpdateProxyMode(proxyDialogMode.value);
  proxyDialogFeedback.value = "";
  proxyDialogFeedbackTone.value = "error";
  proxyDialogOpen.value = false;
}

async function handleFillProxyFromSystem() {
  if (proxyFillingSystem.value) return;
  proxyFillingSystem.value = true;
  try {
    const endpoint = await props.onFillProxyFromSystem(proxyDialogMode.value);
    if (!endpoint) {
      proxyDialogFeedbackTone.value = "error";
      proxyDialogFeedback.value = "未获取到系统代理地址和端口";
      return;
    }

    const address = endpoint.address.trim();
    const port = endpoint.port.trim();
    if (!address || !port) {
      proxyDialogFeedbackTone.value = "error";
      proxyDialogFeedback.value = "未获取到系统代理地址和端口";
      return;
    }

    proxyDialogDraft.value.address = address;
    proxyDialogDraft.value.port = port;
    proxyDialogFeedbackTone.value = "success";
    proxyDialogFeedback.value = "已自动获取系统代理地址和端口";
  } finally {
    proxyFillingSystem.value = false;
  }
}

/**
 * 返回代理设置弹窗当前应显示的标题。
 */
function proxyDialogTitle() {
  return proxyDialogMode.value === "https" ? "HTTPS 代理设置" : "SOCKS 代理设置";
}


defineExpose({
  openProxyDialog,
  closeProxyDialog,
  openCdnDialog,
  closeCdnDialog
});
</script>

<template>
    <!-- HTTPS / SOCKS 代理设置弹窗 -->
    <div
        v-if="proxyDialogOpen"
        class="netd-backdrop"
        @click="closeProxyDialog"
    >
      <div
          ref="proxyDialogRef"
          class="netd-dialog netd-dialog-proxy"
          :class="{ dragging: proxyDialogDragging }"
          :style="{ left: `${proxyDialogPosition.x}px`, top: `${proxyDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          :aria-label="proxyDialogTitle()"
          @click.stop
      >
        <header
            class="netd-header dialog-drag-handle"
            @pointerdown="startDrag('proxy', $event)"
        >
          <div class="netd-header-left">
            <span class="netd-header-icon" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                <path d="M10 2.6 16 5.1v4.7c0 3.7-2.5 6.6-6 7.6-3.5-1-6-3.9-6-7.6V5.1l6-2.5Z" />
                <path d="M7.5 10.1 9.2 11.8 12.8 8.2" />
              </svg>
            </span>
            <div class="netd-header-copy">
              <h3 class="netd-title">{{ proxyDialogTitle() }}</h3>
              <p class="netd-subtitle">配置代理服务器地址与端口，提升海外视频解析稳定性</p>
            </div>
          </div>
          <button
              class="netd-close-btn"
              type="button"
              title="关闭"
              aria-label="关闭"
              @click="closeProxyDialog"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
              <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
            </svg>
          </button>
        </header>

        <div class="netd-body">
          <!-- 状态反馈横幅 -->
          <div
              v-if="proxyDialogFeedback"
              :class="['netd-status-banner', `is-${proxyDialogFeedbackTone}`]"
          >
            <svg v-if="proxyDialogFeedbackTone === 'success'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="m5.5 8.2 1.8 1.8 3.4-3.6" />
            </svg>
            <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="M8 5.2v3.3M8 10.9h.01" />
            </svg>
            <span>{{ proxyDialogFeedback }}</span>
          </div>

          <!-- 分区一：服务器配置主卡片（浅柔灰托起纯白实体输入框 + host : port） -->
          <section class="netd-server-card">
            <div class="netd-section-head">
              <span class="netd-section-title">服务器信息</span>
              <button
                  class="netd-soft-action-btn"
                  type="button"
                  :disabled="proxyFillingSystem"
                  @click="handleFillProxyFromSystem"
              >
                <svg
                    :class="{ spinning: proxyFillingSystem }"
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.65"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                >
                  <path d="M8 2.2v2.1M8 11.7v2.1M2.2 8h2.1M11.7 8h2.1" />
                  <circle cx="8" cy="8" r="2.6" />
                </svg>
                <span>{{ proxyFillingSystem ? "获取中..." : "自动获取地址和端口" }}</span>
              </button>
            </div>

            <div class="netd-proxy-server-grid">
              <div class="netd-field">
                <span class="netd-field-label">地址</span>
                <input
                    class="netd-input is-mono"
                    type="text"
                    :value="proxyDialogDraft.address"
                    placeholder="例如: 127.0.0.1 或 proxy.example.com"
                    @input="handleProxyFieldUpdate('address', ($event.target as HTMLInputElement).value)"
                />
              </div>
              <span class="netd-host-colon" aria-hidden="true">:</span>
              <div class="netd-field">
                <span class="netd-field-label">端口</span>
                <input
                    class="netd-input is-mono is-tabular"
                    type="text"
                    :value="proxyDialogDraft.port"
                    placeholder="7890"
                    @input="handleProxyFieldUpdate('port', ($event.target as HTMLInputElement).value)"
                />
              </div>
            </div>
          </section>

          <!-- 分区二：身份验证（智能可折叠开关卡片） -->
          <section class="netd-auth-card">
            <div class="netd-auth-head-row">
              <div class="netd-auth-head">
                <svg class="netd-auth-lock-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="3.2" y="7.2" width="9.6" height="6.4" rx="1.8" />
                  <path d="M5.4 7.2V5.3a2.6 2.6 0 0 1 5.2 0v1.9" />
                </svg>
                <span class="netd-section-title">身份验证</span>
                <span class="netd-optional-badge">可选</span>
              </div>
              <label class="netd-switch" :title="proxyAuthEnabled ? '关闭身份验证' : '开启身份验证'">
                <input
                    type="checkbox"
                    :checked="proxyAuthEnabled"
                    @change="proxyAuthEnabled = ($event.target as HTMLInputElement).checked"
                />
                <span class="netd-switch-track" aria-hidden="true">
                  <span class="netd-switch-thumb"></span>
                </span>
              </label>
            </div>

            <p v-if="!proxyAuthEnabled" class="netd-auth-collapsed-hint">
              如需代理鉴权可开启此项
            </p>

            <div v-else class="netd-auth-grid">
              <div class="netd-field">
                <span class="netd-field-label">用户名</span>
                <input
                    class="netd-input"
                    type="text"
                    :value="proxyDialogDraft.username"
                    placeholder="没有可留空"
                    @input="handleProxyFieldUpdate('username', ($event.target as HTMLInputElement).value)"
                />
              </div>
              <div class="netd-field">
                <span class="netd-field-label">密码</span>
                <div class="netd-password-wrap">
                  <input
                      class="netd-input is-has-suffix"
                      :type="proxyPasswordVisible ? 'text' : 'password'"
                      :value="proxyDialogDraft.password"
                      placeholder="没有可留空"
                      @input="handleProxyFieldUpdate('password', ($event.target as HTMLInputElement).value)"
                  />
                  <button
                      class="netd-eye-btn"
                      type="button"
                      :title="proxyPasswordVisible ? '隐藏密码' : '显示密码'"
                      :aria-label="proxyPasswordVisible ? '隐藏密码' : '显示密码'"
                      @click="proxyPasswordVisible = !proxyPasswordVisible"
                  >
                    <svg v-if="proxyPasswordVisible" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M2.2 9s2.6-4.4 6.8-4.4S15.8 9 15.8 9s-2.6 4.4-6.8 4.4S2.2 9 2.2 9Z" />
                      <circle cx="9" cy="9" r="2.1" />
                    </svg>
                    <svg v-else viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M2.5 2.5 15.5 15.5" />
                      <path d="M7.5 4.8A6.9 6.9 0 0 1 9 4.6c4.2 0 6.8 4.4 6.8 4.4a11.7 11.7 0 0 1-2.4 2.8" />
                      <path d="M10.5 13.2A6.9 6.9 0 0 1 9 13.4c-4.2 0-6.8-4.4-6.8-4.4a11.7 11.7 0 0 1 2.8-3.1" />
                    </svg>
                  </button>
                </div>
              </div>
            </div>
          </section>
        </div>

        <footer class="netd-footer">
          <span class="netd-footer-hint">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="M8 7.2v3.6M8 5.2h.01" />
            </svg>
            <span>仅在保存后生效</span>
          </span>
          <div class="netd-footer-actions">
            <button class="netd-cancel-btn" type="button" @click="closeProxyDialog">取消</button>
            <button class="netd-confirm-btn" type="button" @click="handleProxyDialogConfirm">确定</button>
          </div>
        </footer>
      </div>
    </div>

    <!-- 优质商业 CDN / 自定义 CDN 设置弹窗 -->
    <div
        v-if="cdnDialogOpen"
        class="netd-backdrop"
        @click="closeCdnDialog"
    >
      <div
          ref="cdnDialogRef"
          :class="['netd-dialog', cdnDialogMode === 'commercial' ? 'netd-dialog-cdn-commercial' : 'netd-dialog-cdn-custom', { dragging: cdnDialogDragging }]"
          :style="{ left: `${cdnDialogPosition.x}px`, top: `${cdnDialogPosition.y}px` }"
          role="dialog"
          aria-modal="true"
          :aria-label="cdnDialogMode === 'commercial' ? '优质商业 CDN 设置' : '自定义 CDN 设置'"
          @click.stop
      >
        <header
            class="netd-header dialog-drag-handle"
            @pointerdown="startDrag('cdn', $event)"
        >
          <div class="netd-header-left">
            <span class="netd-header-icon" aria-hidden="true">
              <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
                <circle cx="10" cy="10" r="7.2" />
                <path d="M3.2 7.6h13.6M3.2 12.4h13.6M10 2.8a10.5 10.5 0 0 1 0 14.4M10 2.8a10.5 10.5 0 0 0 0 14.4" />
              </svg>
            </span>
            <div class="netd-header-copy">
              <h3 class="netd-title">
                {{ cdnDialogMode === "commercial" ? "优质商业 CDN 设置" : "自定义 CDN 设置" }}
              </h3>
              <p class="netd-subtitle">
                {{
                  cdnDialogMode === "commercial"
                    ? "按测速延迟自动排序，选择更快的 B 站直连加速节点"
                    : "填写自定义 B 站直连加速域名并测试连通性"
                }}
              </p>
            </div>
          </div>

          <div class="netd-header-right" @pointerdown.stop>
            <button
                v-if="cdnDialogMode === 'commercial'"
                class="netd-probe-btn"
                type="button"
                :disabled="cdnProbingCommercial"
                @click="handleProbeCommercialCdns"
            >
              <svg
                  v-if="cdnProbingCommercial"
                  class="spinning"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.75"
                  stroke-linecap="round"
                  aria-hidden="true"
              >
                <path d="M13 8a5 5 0 1 1-1.5-3.6" />
              </svg>
              <svg
                  v-else
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.7"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
              >
                <path d="M8.8 2.2 4.2 8.8h3.6l-.6 5 4.6-6.6H8.2l.6-5Z" />
              </svg>
              <span>{{ cdnProbingCommercial ? "测速中..." : "一键测速" }}</span>
            </button>

            <button
                class="netd-close-btn"
                type="button"
                title="关闭"
                aria-label="关闭"
                @click="closeCdnDialog"
            >
              <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                <path d="M4.5 4.5 13.5 13.5M13.5 4.5l-9 9" />
              </svg>
            </button>
          </div>
        </header>

        <!-- 商业 CDN 节点列表 -->
        <div v-if="cdnDialogMode === 'commercial'" class="netd-body netd-cdn-body">
          <div
              v-if="cdnDialogFeedback"
              :class="['netd-status-banner', `is-${cdnDialogFeedbackTone}`]"
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="M8 5.2v3.3M8 10.9h.01" />
            </svg>
            <span>{{ cdnDialogFeedback }}</span>
          </div>

          <div class="netd-cdn-list" role="radiogroup" aria-label="优质商业 CDN 节点列表">
            <button
                v-for="item in sortedCommercialCdnOptions"
                :key="item.value"
                type="button"
                role="radio"
                class="netd-cdn-card"
                :class="{ active: cdnDialogCommercialDraft === item.value }"
                :aria-checked="cdnDialogCommercialDraft === item.value"
                @click="cdnDialogCommercialDraft = item.value; cdnDialogFeedback = ''"
            >
              <span class="netd-cdn-logo-box" aria-hidden="true">
                <img
                    class="netd-cdn-logo-img"
                    :src="commercialCdnProviderLogos[item.provider].src"
                    :alt="commercialCdnProviderLogos[item.provider].alt"
                />
              </span>

              <span class="netd-cdn-card-mid">
                <span class="netd-cdn-card-top">
                  <span class="netd-cdn-card-name">{{ item.label }}</span>
                  <code class="netd-cdn-host-pill">{{ item.value }}</code>
                </span>
                <span class="netd-cdn-card-desc">{{ item.description }}</span>
              </span>

              <span class="netd-cdn-card-right">
                <span
                    v-if="cdnProbingCommercial"
                    class="netd-latency-pill is-probing"
                >
                  测速中...
                </span>
                <span
                    v-else
                    :class="['netd-latency-pill', cdnLatencyToneClass(cdnProbeResults[item.value])]"
                >
                  {{ cdnLatencyLabel(cdnProbeResults[item.value]) }}
                </span>

                <span class="netd-radio-check" aria-hidden="true">
                  <svg v-if="cdnDialogCommercialDraft === item.value" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
                    <path d="m2.4 6.2 2.4 2.4 4.8-4.8" />
                  </svg>
                </span>
              </span>
            </button>
          </div>
        </div>

        <!-- 自定义 CDN 主体 -->
        <div v-else class="netd-body">
          <div class="netd-field">
            <span class="netd-field-label">自定义 CDN 域名</span>
            <div class="netd-custom-cdn-row">
              <div class="netd-url-wrap">
                <span class="netd-url-prefix-icon" aria-hidden="true">
                  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M6.8 9.2a3 3 0 0 0 4.2 0l1.9-1.9a3 3 0 0 0-4.2-4.2l-1 1" />
                    <path d="M9.2 6.8a3 3 0 0 0-4.2 0L3.1 8.7a3 3 0 0 0 4.2 4.2l1-1" />
                  </svg>
                </span>
                <input
                    class="netd-url-input"
                    type="text"
                    :value="cdnDialogCustomDraft"
                    placeholder="例如：upos-sz-mirrorcos.bilivideo.com"
                    @input="cdnDialogCustomDraft = ($event.target as HTMLInputElement).value; cdnDialogFeedback = ''"
                />
                <button
                    v-if="cdnDialogCustomDraft"
                    class="netd-url-clear"
                    type="button"
                    title="清空域名"
                    aria-label="清空域名"
                    @click="cdnDialogCustomDraft = ''; cdnDialogFeedback = ''"
                >
                  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
                    <path d="M4.5 4.5 11.5 11.5M11.5 4.5l-7 7" />
                  </svg>
                </button>
              </div>

              <button
                  class="netd-test-btn"
                  type="button"
                  :disabled="cdnProbingCustom"
                  @click="handleProbeCustomCdn"
              >
                <svg
                    v-if="cdnProbingCustom"
                    class="spinning"
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.75"
                    stroke-linecap="round"
                    aria-hidden="true"
                >
                  <path d="M13 8a5 5 0 1 1-1.5-3.6" />
                </svg>
                <svg
                    v-else
                    viewBox="0 0 16 16"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.65"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                >
                  <path d="M3.2 10.6a6.8 6.8 0 0 1 9.6 0M5.3 12.6a3.9 3.9 0 0 1 5.4 0M1.8 8.3a9.2 9.2 0 0 1 12.4 0" />
                  <circle cx="8" cy="13.5" r="0.8" fill="currentColor" stroke="none" />
                </svg>
                <span>{{ cdnProbingCustom ? "测试中..." : "测试连通性" }}</span>
              </button>
            </div>
          </div>

          <div
              v-if="cdnDialogFeedback"
              :class="['netd-status-banner', `is-${cdnDialogFeedbackTone}`]"
          >
            <svg v-if="cdnDialogFeedbackTone === 'success'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="m5.5 8.2 1.8 1.8 3.4-3.6" />
            </svg>
            <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="M8 5.2v3.3M8 10.9h.01" />
            </svg>
            <span>{{ cdnDialogFeedback }}</span>
          </div>

          <div class="netd-info-card">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="8" cy="8" r="6" />
              <path d="M8 7.2v3.6M8 5.2h.01" />
            </svg>
            <span>
              支持填写纯域名或带 https:// 前缀；仅对 B 站官方直连生效，若该节点不可用会自动回退默认节点。
            </span>
          </div>
        </div>

        <footer class="netd-footer">
          <span v-if="cdnDialogMode === 'commercial'" class="netd-footer-selection">
            已选：<strong>{{ selectedCommercialCdnLabel }}</strong>
          </span>
          <span v-else class="netd-footer-hint">支持纯域名或 https:// 地址</span>
          <div class="netd-footer-actions">
            <button class="netd-cancel-btn" type="button" @click="closeCdnDialog">取消</button>
            <button class="netd-confirm-btn" type="button" @click="handleCdnDialogConfirm">确定</button>
          </div>
        </footer>
      </div>
    </div>
</template>

