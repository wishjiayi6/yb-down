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

function cdnLatencyToneClass(result?: BiliCdnProbeResult) {
  if (!result) return "";
  if (!result.reachable || typeof result.latencyMs !== "number") return "is-slow";
  if (result.latencyMs < 80) return "is-fast";
  if (result.latencyMs <= 200) return "is-medium";
  return "is-slow";
}

function cdnLatencyLabel(result?: BiliCdnProbeResult) {
  if (!result) return "";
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
  props.onUpdateProxyField(proxyDialogMode.value, "username", proxyDialogDraft.value.username.trim());
  props.onUpdateProxyField(proxyDialogMode.value, "password", proxyDialogDraft.value.password);
  props.onUpdateProxyMode(proxyDialogMode.value);
  proxyDialogFeedback.value = "";
  proxyDialogFeedbackTone.value = "error";
  proxyDialogOpen.value = false;
}

async function handleFillProxyFromSystem() {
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
}

/**
 * 返回代理设置弹窗当前应显示的标题。
 */
function proxyDialogTitle() {
  return proxyDialogMode.value === "https" ? "Https代理设置" : "socket代理设置";
}


defineExpose({
  openProxyDialog,
  closeProxyDialog,
  openCdnDialog,
  closeCdnDialog
});
</script>

<template>
    <div
        v-if="proxyDialogOpen"
        class="settings-subtitle-dialog-mask"
        @click="closeProxyDialog"
    >
      <div
          ref="proxyDialogRef"
          class="settings-proxy-dialog"
          :class="{ dragging: proxyDialogDragging }"
          :style="{ left: `${proxyDialogPosition.x}px`, top: `${proxyDialogPosition.y}px` }"
          @click.stop
      >
        <div
            class="settings-subtitle-dialog-head settings-proxy-dialog-head dialog-drag-handle"
            @pointerdown="startDrag('proxy', $event)"
        >
          <p class="settings-subtitle-dialog-title">🌐 {{ proxyDialogTitle() }}</p>
          <p
              v-if="proxyDialogFeedback"
              class="settings-proxy-dialog-feedback"
              :class="`is-${proxyDialogFeedbackTone}`"
          >
            {{ proxyDialogFeedback }}
          </p>
          <div class="inline-actions settings-proxy-dialog-actions" @pointerdown.stop>
            <button class="ghost-btn" type="button" @click="handleFillProxyFromSystem">自动获取地址和端口</button>
          </div>
        </div>
        <div class="settings-proxy-dialog-grid">
          <label>
            地址
            <input
                :value="proxyDialogDraft.address"
                placeholder="例如: 127.0.0.1 或 proxy.example.com"
                @input="handleProxyFieldUpdate('address', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <label>
            端口
            <input
                :value="proxyDialogDraft.port"
                placeholder="例如: 7890"
                @input="handleProxyFieldUpdate('port', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <label>
            用户名
            <input
                :value="proxyDialogDraft.username"
                placeholder="没有可留空"
                @input="handleProxyFieldUpdate('username', ($event.target as HTMLInputElement).value)"
            />
          </label>
          <label>
            密码
            <input
                :value="proxyDialogDraft.password"
                type="password"
                placeholder="没有可留空"
                @input="handleProxyFieldUpdate('password', ($event.target as HTMLInputElement).value)"
            />
          </label>
        </div>
        <div class="settings-proxy-dialog-footer">
          <button class="primary-btn settings-proxy-dialog-submit" type="button" @click="handleProxyDialogConfirm">确定</button>
          <button class="ghost-btn settings-proxy-dialog-cancel" type="button" @click="closeProxyDialog">取消</button>
        </div>
      </div>
    </div>

    <div
        v-if="cdnDialogOpen"
        class="settings-subtitle-dialog-mask"
        @click="closeCdnDialog"
    >
      <div
          ref="cdnDialogRef"
          class="settings-cdn-dialog"
          :class="{ dragging: cdnDialogDragging }"
          :style="{ left: `${cdnDialogPosition.x}px`, top: `${cdnDialogPosition.y}px` }"
          @click.stop
      >
        <div
            class="settings-subtitle-dialog-head settings-cdn-dialog-head dialog-drag-handle"
            :class="{ 'is-commercial': cdnDialogMode === 'commercial' }"
            @pointerdown="startDrag('cdn', $event)"
        >
          <p class="settings-subtitle-dialog-title">
            🌐 {{ cdnDialogMode === "commercial" ? "优质商业 CDN 设置" : "自定义 CDN 设置" }}
          </p>
          <p
              v-if="cdnDialogFeedback"
              class="settings-proxy-dialog-feedback"
              :class="`is-${cdnDialogFeedbackTone}`"
          >
            {{ cdnDialogFeedback }}
          </p>
          <div class="inline-actions settings-cdn-dialog-actions" @pointerdown.stop>
            <button
                v-if="cdnDialogMode === 'commercial'"
                class="ghost-btn"
                type="button"
                :disabled="cdnProbingCommercial"
                @click="handleProbeCommercialCdns"
            >
              {{ cdnProbingCommercial ? "⚡ 测速中..." : "⚡ 一键测速" }}
            </button>
            <button
                v-else
                class="ghost-btn"
                type="button"
                :disabled="cdnProbingCustom"
                @click="handleProbeCustomCdn"
            >
              {{ cdnProbingCustom ? "测试中..." : "测试连通性" }}
            </button>
          </div>
        </div>

        <div v-if="cdnDialogMode === 'commercial'" class="settings-cdn-node-list" role="radiogroup" aria-label="优质商业 CDN 节点列表">
          <button
              v-for="item in sortedCommercialCdnOptions"
              :key="item.value"
              type="button"
              role="radio"
              class="settings-cdn-node-card"
              :class="{ active: cdnDialogCommercialDraft === item.value }"
              :aria-checked="cdnDialogCommercialDraft === item.value"
              @click="cdnDialogCommercialDraft = item.value; cdnDialogFeedback = ''"
          >
            <div class="settings-cdn-node-card-head">
              <span class="settings-proxy-mode-dot"></span>
              <span class="settings-cdn-node-title">{{ item.label }}</span>
              <img
                  class="settings-cdn-node-logo"
                  :src="commercialCdnProviderLogos[item.provider].src"
                  :alt="commercialCdnProviderLogos[item.provider].alt"
              />
              <code class="settings-cdn-node-host">{{ item.value }}</code>
            </div>
            <div class="settings-cdn-node-card-foot">
              <p class="settings-cdn-node-desc">{{ item.description }}</p>
              <span
                  v-if="cdnProbingCommercial"
                  class="settings-cdn-latency-badge is-probing"
              >
                测速中...
              </span>
              <span
                  v-else-if="cdnProbeResults[item.value]"
                  class="settings-cdn-latency-badge"
                  :class="cdnLatencyToneClass(cdnProbeResults[item.value])"
              >
                {{ cdnLatencyLabel(cdnProbeResults[item.value]) }}
              </span>
            </div>
          </button>
        </div>

        <div v-else class="settings-cdn-custom-body">
          <label class="settings-cdn-custom-field">
            <span class="settings-cdn-custom-label">自定义 CDN 域名</span>
            <input
                class="settings-cdn-input"
                type="text"
                :value="cdnDialogCustomDraft"
                placeholder="例如：upos-sz-mirrorcos.bilivideo.com"
                @input="cdnDialogCustomDraft = ($event.target as HTMLInputElement).value; cdnDialogFeedback = ''"
            />
          </label>
          <p class="settings-cdn-hint">
            支持填写纯域名或带 https:// 前缀；仅对 B 站官方直连生效，若该节点不可用会自动回退默认节点。
          </p>
        </div>

        <div class="settings-proxy-dialog-footer">
          <button class="primary-btn settings-proxy-dialog-submit" type="button" @click="handleCdnDialogConfirm">确定</button>
          <button class="ghost-btn settings-proxy-dialog-cancel" type="button" @click="closeCdnDialog">取消</button>
        </div>
      </div>
    </div>

</template>

