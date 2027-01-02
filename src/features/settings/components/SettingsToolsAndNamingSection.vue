<script setup lang="ts">
import CenteredSelect from "../../download/components/CenteredSelect.vue";
import SettingsAboutSection from "./SettingsAboutSection.vue";
import bilibiliNameLogo from "../../../assets/settings/name/bilibili.png";
import denoToolLogo from "../../../assets/settings/tool/deno.png";
import ffmpegToolLogo from "../../../assets/settings/tool/ffmpeg.png";
import poTokenProviderToolLogo from "../../../assets/settings/tool/po_token provider.png";
import ytDlpToolLogo from "../../../assets/settings/tool/yt_dlp.png";
import youtubeNameLogo from "../../../assets/settings/name/youtube.png";
import {
  formatCompactVersion,
  namingSegmentOptions,
  ytDlpChannelOptions
} from "./settingsPageOptions";
import type {
  ToolUpdateState,
  ToolUpdateTarget,
  YtDlpUpdateChannel
} from "../../downloader/types";

type NamingSegmentKey = "outerFolder" | "subFolder" | "fileName";

defineProps<{
  ytDlpSelectedChannel: YtDlpUpdateChannel;
  ytDlpStableUpdate: ToolUpdateState;
  ytDlpNightlyUpdate: ToolUpdateState;
  ytDlpUpdateCount: number;
  toolUpdates: Record<ToolUpdateTarget, ToolUpdateState>;
  denoToolUpdateState: ToolUpdateState;
  youtubePoTokenProviderEnabled: boolean;
  poTokenToggleLoading: boolean;
  poTokenToggleError: string;
  ytDlpPluginRuntimeLoading: boolean;
  selectedYtDlpUpdateState: () => ToolUpdateState;
  hasToolUpdateBadge: (state: ToolUpdateState) => boolean;
  biliNamingSegmentChecked: (key: NamingSegmentKey) => boolean;
  biliNamingSegmentSavedModeCount: (key: NamingSegmentKey) => number;
  youtubeNamingSegmentChecked: (key: NamingSegmentKey) => boolean;
  youtubeNamingSegmentSavedModeCount: (key: NamingSegmentKey) => number;
  onYtDlpChannelChange: (channel: YtDlpUpdateChannel) => void;
  onOpenYtDlpChannelDialog: () => void;
  onOpenFfmpegDialog: () => void;
  onOpenDenoDialog: () => void;
  onToggleYoutubePoTokenProvider: (event: Event) => void;
  onOpenPoTokenRuntimeDialog: () => void;
  onBiliNamingSegmentClick: (key: NamingSegmentKey) => void;
  onYoutubeNamingSegmentClick: (key: NamingSegmentKey) => void;
}>();

function formatVersionPill(raw?: string | null): string {
  const value = (raw || "").trim();
  if (!value) return "未安装";
  return /^v/i.test(value) ? value : `v${value}`;
}
</script>

<template>
  <!-- 分组 3：工具设置 -->
  <section id="settings-group-tools" class="stg-group">
    <h2 class="stg-group-title">
      <span class="stg-group-bar" aria-hidden="true"></span>
      <span>工具设置</span>
    </h2>

    <div class="stg-card">
      <!-- yt-dlp -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-neutral" aria-hidden="true">
            <img :src="ytDlpToolLogo" alt="" class="stg-icon-img" />
          </span>
          <div class="stg-row-copy">
            <div class="stg-title-line">
              <span class="stg-row-title">yt-dlp 设置</span>
              <span class="stg-ver-pill">{{ formatVersionPill(selectedYtDlpUpdateState().installedVersion) }}</span>
            </div>
            <span class="stg-row-desc">负责解析和下载 B 站与 YouTube 视频</span>
          </div>
        </div>
        <div class="stg-row-right">
          <CenteredSelect
            class="settings-centered-select settings-defaults-select stg-select stg-select-channel"
            :model-value="ytDlpSelectedChannel"
            :options="ytDlpChannelOptions"
            @update:model-value="onYtDlpChannelChange($event as YtDlpUpdateChannel)"
          />
          <button
            :class="['stg-btn-secondary', { 'has-update': ytDlpUpdateCount > 0 }]"
            type="button"
            :disabled="ytDlpStableUpdate.checking || ytDlpStableUpdate.updating || ytDlpNightlyUpdate.checking || ytDlpNightlyUpdate.updating"
            @click="onOpenYtDlpChannelDialog"
          >
            <svg
              :class="{ spinning: selectedYtDlpUpdateState().checking }"
              viewBox="0 0 18 18"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
              <path d="M14.6 3.5v3.2h-3.2" />
            </svg>
            <span>{{ selectedYtDlpUpdateState().checking ? "检查中..." : "检查更新" }}</span>
            <span v-if="ytDlpUpdateCount > 0" class="stg-update-dot-badge">NEW</span>
          </button>
        </div>
      </div>

      <!-- FFmpeg -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-neutral" aria-hidden="true">
            <img :src="ffmpegToolLogo" alt="" class="stg-icon-img" />
          </span>
          <div class="stg-row-copy">
            <div class="stg-title-line">
              <span class="stg-row-title">FFmpeg 设置</span>
              <span class="stg-ver-pill">{{ formatVersionPill(formatCompactVersion(toolUpdates.ffmpeg.installedVersion)) }}</span>
            </div>
            <span class="stg-row-desc">负责合成下载的视频流与音频流，并支持剪辑转码</span>
          </div>
        </div>
        <div class="stg-row-right">
          <button
            :class="['stg-btn-secondary', { 'has-update': hasToolUpdateBadge(toolUpdates.ffmpeg) }]"
            type="button"
            :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating"
            @click="onOpenFfmpegDialog"
          >
            <svg
              :class="{ spinning: toolUpdates.ffmpeg.checking }"
              viewBox="0 0 18 18"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
              <path d="M14.6 3.5v3.2h-3.2" />
            </svg>
            <span>{{ toolUpdates.ffmpeg.checking ? "检查中..." : "检查更新" }}</span>
            <span v-if="hasToolUpdateBadge(toolUpdates.ffmpeg)" class="stg-update-dot-badge">NEW</span>
          </button>
        </div>
      </div>

      <!-- Deno -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-neutral" aria-hidden="true">
            <img :src="denoToolLogo" alt="" class="stg-icon-img" />
          </span>
          <div class="stg-row-copy">
            <div class="stg-title-line">
              <span class="stg-row-title">Deno 设置</span>
              <span class="stg-ver-pill">{{ formatVersionPill(denoToolUpdateState.installedVersion) }}</span>
            </div>
            <span class="stg-row-desc">yt-dlp 与 PO Token provider 的 JavaScript 运行环境</span>
          </div>
        </div>
        <div class="stg-row-right">
          <button
            :class="['stg-btn-secondary', { 'has-update': hasToolUpdateBadge(denoToolUpdateState) }]"
            type="button"
            :disabled="denoToolUpdateState.checking || denoToolUpdateState.updating"
            @click="onOpenDenoDialog"
          >
            <svg
              :class="{ spinning: denoToolUpdateState.checking }"
              viewBox="0 0 18 18"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M14.6 9a5.6 5.6 0 1 1-1.6-4" />
              <path d="M14.6 3.5v3.2h-3.2" />
            </svg>
            <span>{{ denoToolUpdateState.checking ? "检查中..." : "检查更新" }}</span>
            <span v-if="hasToolUpdateBadge(denoToolUpdateState)" class="stg-update-dot-badge">NEW</span>
          </button>
        </div>
      </div>

      <!-- PO Token provider -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-blue" aria-hidden="true">
            <svg viewBox="0 0 24 24" class="stg-icon-svg" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="8.5" cy="14.5" r="4.2" />
              <path d="m11.6 11.4 7.2-7.2M16.2 6.8l2.2 2.2M13.8 9.2l2 2" />
            </svg>
          </span>
          <div class="stg-row-copy">
            <div class="stg-title-line">
              <span class="stg-row-title">PO Token provider</span>
              <span :class="['stg-status-pill', youtubePoTokenProviderEnabled ? 'is-on' : 'is-off']">
                <span class="stg-status-dot" aria-hidden="true"></span>
                <span>{{ youtubePoTokenProviderEnabled ? "已启用" : "已关闭" }}</span>
              </span>
            </div>
            <span class="stg-row-desc">一定程度上绕过 YouTube 403 错误或人机检查</span>
            <span v-if="poTokenToggleError" class="stg-inline-error">{{ poTokenToggleError }}</span>
          </div>
        </div>
        <div class="stg-row-right">
          <label class="stg-switch" :title="poTokenToggleLoading ? '切换中...' : '启动 PO Token 插件'">
            <input
              type="checkbox"
              :checked="youtubePoTokenProviderEnabled"
              :disabled="poTokenToggleLoading"
              @change="onToggleYoutubePoTokenProvider"
            />
            <span class="stg-switch-track" aria-hidden="true">
              <span class="stg-switch-thumb"></span>
            </span>
          </label>
          <button
            class="stg-btn-secondary"
            type="button"
            :disabled="ytDlpPluginRuntimeLoading"
            @click="onOpenPoTokenRuntimeDialog"
          >
            <svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <circle cx="9" cy="9" r="6.2" />
              <path d="M9 5.5v3.5l2.3 1.4" />
            </svg>
            <span>{{ ytDlpPluginRuntimeLoading ? "检测中..." : "检测环境" }}</span>
          </button>
        </div>
      </div>
    </div>
  </section>

  <!-- 分组 4：命名设置 -->
  <section id="settings-group-naming" class="stg-group">
    <h2 class="stg-group-title">
      <span class="stg-group-bar" aria-hidden="true"></span>
      <span>命名设置</span>
    </h2>

    <div class="stg-card">
      <!-- B 站命名 -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-bili" aria-hidden="true">
            <img :src="bilibiliNameLogo" alt="" class="stg-icon-img" />
          </span>
          <div class="stg-row-copy">
            <span class="stg-row-title">B 站命名</span>
            <span class="stg-row-desc">自定义文件夹及文件名的命名规则</span>
          </div>
        </div>
        <div class="stg-row-right">
          <div class="stg-naming-pills" role="group" aria-label="B 站命名">
            <button
              v-for="option in namingSegmentOptions"
              :key="option.key"
              :class="['stg-naming-pill', { active: biliNamingSegmentChecked(option.key) }]"
              type="button"
              @click="onBiliNamingSegmentClick(option.key)"
            >
              <svg v-if="option.key === 'outerFolder'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.2 4.5A1.4 1.4 0 0 1 3.6 3.1h2.8l1.2 1.4h4.8a1.4 1.4 0 0 1 1.4 1.4v5.7A1.4 1.4 0 0 1 12.4 13H3.6a1.4 1.4 0 0 1-1.4-1.4V4.5Z" />
              </svg>
              <svg v-else-if="option.key === 'subFolder'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.5 3.5v7.5A1.5 1.5 0 0 0 4 12.5h9.5" />
                <rect x="6" y="4.5" width="7.5" height="5.2" rx="1.2" />
              </svg>
              <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9.5 2.2H4.6A1.4 1.4 0 0 0 3.2 3.6v8.8a1.4 1.4 0 0 0 1.4 1.4h6.8a1.4 1.4 0 0 0 1.4-1.4V5.5l-3.3-3.3Z" />
                <path d="M9.5 2.2v3.3h3.3" />
              </svg>
              <span>{{ option.label }}</span>
              <span
                v-if="biliNamingSegmentSavedModeCount(option.key) > 0"
                class="stg-naming-checks"
                aria-label="已保存命名配置"
              >
                <span
                  v-for="index in biliNamingSegmentSavedModeCount(option.key)"
                  :key="`${option.key}-saved-${index}`"
                  aria-hidden="true"
                >✓</span>
              </span>
            </button>
          </div>
        </div>
      </div>

      <!-- YouTube 命名 -->
      <div class="stg-row">
        <div class="stg-row-left">
          <span class="stg-icon-box tone-yt" aria-hidden="true">
            <img :src="youtubeNameLogo" alt="" class="stg-icon-img" />
          </span>
          <div class="stg-row-copy">
            <span class="stg-row-title">YouTube 命名</span>
            <span class="stg-row-desc">自定义文件夹及文件名的命名规则</span>
          </div>
        </div>
        <div class="stg-row-right">
          <div class="stg-naming-pills" role="group" aria-label="YouTube 命名">
            <button
              v-for="option in namingSegmentOptions"
              :key="option.key"
              :class="['stg-naming-pill', { active: youtubeNamingSegmentChecked(option.key) }]"
              type="button"
              @click="onYoutubeNamingSegmentClick(option.key)"
            >
              <svg v-if="option.key === 'outerFolder'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.2 4.5A1.4 1.4 0 0 1 3.6 3.1h2.8l1.2 1.4h4.8a1.4 1.4 0 0 1 1.4 1.4v5.7A1.4 1.4 0 0 1 12.4 13H3.6a1.4 1.4 0 0 1-1.4-1.4V4.5Z" />
              </svg>
              <svg v-else-if="option.key === 'subFolder'" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2.5 3.5v7.5A1.5 1.5 0 0 0 4 12.5h9.5" />
                <rect x="6" y="4.5" width="7.5" height="5.2" rx="1.2" />
              </svg>
              <svg v-else viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9.5 2.2H4.6A1.4 1.4 0 0 0 3.2 3.6v8.8a1.4 1.4 0 0 0 1.4 1.4h6.8a1.4 1.4 0 0 0 1.4-1.4V5.5l-3.3-3.3Z" />
                <path d="M9.5 2.2v3.3h3.3" />
              </svg>
              <span>{{ option.label }}</span>
              <span
                v-if="youtubeNamingSegmentSavedModeCount(option.key) > 0"
                class="stg-naming-checks"
                aria-label="已保存命名配置"
              >
                <span
                  v-for="index in youtubeNamingSegmentSavedModeCount(option.key)"
                  :key="`${option.key}-youtube-saved-${index}`"
                  aria-hidden="true"
                >✓</span>
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </section>

  <SettingsAboutSection />
</template>
