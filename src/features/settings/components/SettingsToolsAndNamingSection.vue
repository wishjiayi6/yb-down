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
</script>

<template>
  <p class="section-label">工具设置</p>

  <div class="settings-download-row settings-download-row-wide">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="ytDlpToolLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy settings-download-copy-yt-dlp">
        <span class="settings-path-label">yt-dlp设置</span>
        <span class="settings-tool-version">{{ selectedYtDlpUpdateState().installedVersion || "未安装 / 未识别" }}</span>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card">
        <div class="dialog-group settings-tool-card">
          <div class="inline-actions settings-tool-actions" style="justify-content: space-between; align-items: center; flex-wrap: nowrap; width: 100%;">
            <div class="inline-actions settings-tool-copy" style="gap: 1rem; flex-wrap: nowrap;">
              <span class="settings-inline-head-description">负责解析和下载B站和Youtube视频</span>
            </div>
            <div class="inline-actions" style="justify-content: flex-end; flex-wrap: nowrap;">
              <CenteredSelect
                class="settings-centered-select settings-defaults-select settings-tool-channel-select"
                :model-value="ytDlpSelectedChannel"
                :options="ytDlpChannelOptions"
                @update:model-value="onYtDlpChannelChange($event as YtDlpUpdateChannel)"
              />
              <button
                class="ghost-btn tool-update-check-btn"
                type="button"
                :disabled="ytDlpStableUpdate.checking || ytDlpStableUpdate.updating || ytDlpNightlyUpdate.checking || ytDlpNightlyUpdate.updating"
                @click="onOpenYtDlpChannelDialog"
              >
                {{ selectedYtDlpUpdateState().checking ? "检查中..." : "检查更新" }}
                <span
                  v-if="ytDlpUpdateCount > 0"
                  class="tool-update-new-badge"
                >更新</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>

  <div class="settings-download-row settings-download-row-wide">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="ffmpegToolLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy settings-download-copy-compact">
        <span class="settings-path-label">ffmpeg 设置</span>
        <span class="settings-tool-version">{{ formatCompactVersion(toolUpdates.ffmpeg.installedVersion) || "未安装 / 未识别" }}</span>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card">
        <div class="dialog-group settings-tool-card">
          <div class="inline-actions settings-tool-actions" style="justify-content: space-between; align-items: center; flex-wrap: nowrap; width: 100%;">
            <div class="inline-actions settings-tool-copy" style="gap: 1rem; flex-wrap: nowrap;">
              <span class="settings-inline-head-description">负责合成下载的视频文件和音频文件</span>
            </div>
            <div class="inline-actions" style="justify-content: flex-end; flex-wrap: nowrap;">
              <button class="ghost-btn tool-update-check-btn" type="button" :disabled="toolUpdates.ffmpeg.checking || toolUpdates.ffmpeg.updating" @click="onOpenFfmpegDialog">
                {{ toolUpdates.ffmpeg.checking ? "检查中..." : "检查更新" }}
                <span v-if="hasToolUpdateBadge(toolUpdates.ffmpeg)" class="tool-update-new-badge">更新</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>

  <div class="settings-download-row settings-download-row-wide settings-po-token-row">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="denoToolLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy settings-download-copy-compact">
        <span class="settings-path-label">Deno 设置</span>
        <span class="settings-tool-version">{{ denoToolUpdateState.installedVersion || "未安装 / 未识别" }}</span>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card">
        <div class="dialog-group settings-tool-card">
          <div class="inline-actions settings-tool-actions" style="justify-content: space-between; align-items: center; flex-wrap: nowrap; width: 100%;">
            <div class="inline-actions settings-tool-copy" style="gap: 1rem; flex-wrap: nowrap;">
              <span class="settings-inline-head-description">yt-dlp和PO Token provider运行环境</span>
            </div>
            <div class="inline-actions" style="justify-content: flex-end; flex-wrap: nowrap;">
              <button class="ghost-btn tool-update-check-btn" type="button" :disabled="denoToolUpdateState.checking || denoToolUpdateState.updating" @click="onOpenDenoDialog">
                {{ denoToolUpdateState.checking ? "检查中..." : "检查更新" }}
                <span v-if="hasToolUpdateBadge(denoToolUpdateState)" class="tool-update-new-badge">更新</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>

  <div class="settings-download-row settings-download-row-wide">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="poTokenProviderToolLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy settings-download-copy-compact">
        <span class="settings-path-label">PO Token provider</span>
        <span class="settings-tool-version">{{ youtubePoTokenProviderEnabled ? "已开启" : "已关闭" }}</span>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card">
        <div class="dialog-group settings-tool-card">
          <div class="settings-po-token-actions">
            <span class="settings-inline-head-description settings-po-token-description">
              一定程度上绕过403错误或机器人检查
            </span>
            <label class="settings-ios-switch">
              <input
                type="checkbox"
                :checked="youtubePoTokenProviderEnabled"
                :disabled="poTokenToggleLoading"
                @change="onToggleYoutubePoTokenProvider"
              />
              <span class="settings-ios-switch-track" aria-hidden="true">
                <span class="settings-ios-switch-thumb"></span>
              </span>
              <span class="settings-ios-switch-label">{{ poTokenToggleLoading ? "切换中..." : "启动 PO 的插件" }}</span>
            </label>
            <button
              class="ghost-btn"
              type="button"
              :disabled="ytDlpPluginRuntimeLoading"
              @click="onOpenPoTokenRuntimeDialog"
            >
              {{ ytDlpPluginRuntimeLoading ? "检测中..." : "检测环境" }}
            </button>
          </div>
          <p v-if="poTokenToggleError" class="settings-po-token-diagnostic-summary settings-po-token-diagnostic-error" style="margin-top: 8px;">
            {{ poTokenToggleError }}
          </p>
        </div>
      </div>
    </div>
  </div>

  <p class="section-label settings-tool-subsection">命名设置</p>

  <div class="settings-download-row settings-download-row-wide settings-naming-module-row">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="bilibiliNameLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy">
        <div class="settings-defaults-head">
          <div class="settings-defaults-title">
            <span>B站命名</span>
            <span class="settings-inline-head-description">
              自定义文件夹及文件名的命名规则
            </span>
          </div>
        </div>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card settings-naming-module-card">
        <div class="dialog-group settings-tool-card settings-naming-module">
          <div class="settings-preset-picker settings-naming-picker" role="group" aria-label="B站命名">
            <button
              v-for="option in namingSegmentOptions"
              :key="option.key"
              class="settings-preset-option"
              :class="{ active: biliNamingSegmentChecked(option.key) }"
              type="button"
              @click="onBiliNamingSegmentClick(option.key)"
            >
              <span class="settings-preset-copy">
                <strong>{{ option.label }}</strong>
                <span
                  v-if="biliNamingSegmentSavedModeCount(option.key) > 0"
                  class="settings-preset-saved-checks"
                  aria-label="已保存命名配置"
                >
                  <span
                    v-for="index in biliNamingSegmentSavedModeCount(option.key)"
                    :key="`${option.key}-saved-${index}`"
                    class="settings-preset-saved-check"
                    aria-hidden="true"
                  >✓</span>
                </span>
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>

  <div class="settings-download-row settings-download-row-wide settings-naming-module-row">
    <div class="settings-download-meta">
      <span class="settings-download-icon settings-download-icon-static" aria-hidden="true">
        <img :src="youtubeNameLogo" alt="" class="settings-download-icon-image" />
      </span>
      <div class="settings-download-copy">
        <div class="settings-defaults-head">
          <div class="settings-defaults-title">
            <span>YouTube命名</span>
            <span class="settings-inline-head-description">
              自定义文件夹及文件名的命名规则
            </span>
          </div>
        </div>
      </div>
    </div>
    <div class="settings-download-controls">
      <div class="settings-defaults-card settings-naming-module-card">
        <div class="dialog-group settings-tool-card settings-naming-module">
          <div class="settings-preset-picker settings-naming-picker" role="group" aria-label="YouTube命名">
            <button
              v-for="option in namingSegmentOptions"
              :key="option.key"
              class="settings-preset-option"
              :class="{ active: youtubeNamingSegmentChecked(option.key) }"
              type="button"
              @click="onYoutubeNamingSegmentClick(option.key)"
            >
              <span class="settings-preset-copy">
                <strong>{{ option.label }}</strong>
                <span
                  v-if="youtubeNamingSegmentSavedModeCount(option.key) > 0"
                  class="settings-preset-saved-checks"
                  aria-label="已保存命名配置"
                >
                  <span
                    v-for="index in youtubeNamingSegmentSavedModeCount(option.key)"
                    :key="`${option.key}-youtube-saved-${index}`"
                    class="settings-preset-saved-check"
                    aria-hidden="true"
                  >✓</span>
                </span>
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>

  <SettingsAboutSection />
</template>
