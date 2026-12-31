<script setup lang="ts">
import projectLogo from "../../../assets/project-logo.png";

defineProps<{
  visible: boolean;
  onConfirm: () => void;
  onOpenAbout: () => void;
}>();

interface NoticeItem {
  key: "free" | "local" | "privacy" | "copyright";
  title: string;
  desc: string;
}

const noticeItems: NoticeItem[] = [
  {
    key: "free",
    title: "完全免费使用",
    desc: "本软件面向个人免费开放，无付费解锁、无会员订阅、无广告与捆绑插件；若通过付费渠道获取，请注意辨别谨防受骗。",
  },
  {
    key: "local",
    title: "纯本地解析与存储",
    desc: "所有链接解析、音视频下载、任务历史与下载统计均仅在你的设备本地处理并保存，不会向任何第三方服务器上传你的下载内容。",
  },
  {
    key: "privacy",
    title: "账号与 Cookie 安全",
    desc: "B站与 YouTube 的登录态及 Cookie 仅保存在本机应用数据目录中，仅用于访问对应平台资源，可随时在「设置」中一键退出或清除。",
  },
  {
    key: "copyright",
    title: "合规与版权提示",
    desc: "下载内容仅供个人学习与交流，版权归原平台及原作者所有，禁止用于商业或未经授权的传播；请遵守平台服务条款与当地法律法规。",
  },
];
</script>

<template>
  <Teleport to="body">
    <div v-if="visible" class="first-launch-backdrop">
      <div
        class="first-launch-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="first-launch-dialog-title"
        @click.stop
      >
        <header class="first-launch-header">
          <div class="first-launch-logo" aria-hidden="true">
            <img :src="projectLogo" alt="优哔Down logo" class="first-launch-logo-image" />
          </div>
          <div class="first-launch-head-meta">
            <div class="first-launch-title-row">
              <h2 id="first-launch-dialog-title" class="first-launch-title">欢迎使用 优哔Down</h2>
              <span class="first-launch-badge">首次启动说明</span>
            </div>
            <p class="first-launch-subtitle">
              轻量、高速的 B站与 YouTube 本地音视频下载工具，开始前请先阅读以下说明
            </p>
          </div>
        </header>

        <ul class="first-launch-list">
          <li v-for="item in noticeItems" :key="item.key" class="first-launch-item">
            <span class="first-launch-item-icon" :class="`is-${item.key}`" aria-hidden="true">
              <!-- Free / Sparkle heart -->
              <svg v-if="item.key === 'free'" viewBox="0 0 24 24" fill="none">
                <path
                  d="M12 21s-7-4.35-9.2-8.4A5.4 5.4 0 0 1 12 6.4a5.4 5.4 0 0 1 9.2 6.2C19 16.65 12 21 12 21Z"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
              <!-- Local / Hard drive -->
              <svg v-else-if="item.key === 'local'" viewBox="0 0 24 24" fill="none">
                <rect x="3" y="4" width="18" height="16" rx="3" stroke="currentColor" stroke-width="1.9" />
                <path d="M3 14h18" stroke="currentColor" stroke-width="1.9" />
                <circle cx="8" cy="17" r="1" fill="currentColor" />
                <path d="M12 17h5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" />
              </svg>
              <!-- Privacy / Shield -->
              <svg v-else-if="item.key === 'privacy'" viewBox="0 0 24 24" fill="none">
                <path
                  d="M12 3 5 6v6c0 4.5 3 7.8 7 9 4-1.2 7-4.5 7-9V6l-7-3Z"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linejoin="round"
                />
                <path
                  d="m9.2 12.2 2 2 3.8-4"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
              <!-- Copyright / Info -->
              <svg v-else viewBox="0 0 24 24" fill="none">
                <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.9" />
                <path d="M12 10.5v5.2M12 7.6h.01" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
              </svg>
            </span>
            <div class="first-launch-item-body">
              <strong class="first-launch-item-title">{{ item.title }}</strong>
              <p class="first-launch-item-desc">{{ item.desc }}</p>
            </div>
          </li>
        </ul>

        <footer class="first-launch-footer">
          <button
            type="button"
            class="first-launch-link-btn"
            @click="onOpenAbout"
          >
            查看完整免责声明 →
          </button>
          <button
            type="button"
            class="first-launch-confirm-btn"
            @click="onConfirm"
          >
            我已了解，开始使用
          </button>
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.first-launch-backdrop {
  position: fixed;
  inset: 0;
  z-index: 260;
  display: grid;
  place-items: center;
  padding: 24px;
  background: rgba(6, 12, 22, 0.5);
}

.first-launch-dialog {
  position: relative;
  width: min(580px, calc(100vw - 40px));
  max-height: calc(100vh - 56px);
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  border: 1px solid var(--panel-border);
  background: var(--panel-bg);
  color: var(--app-text);
  box-shadow: var(--shadow-soft);
  overflow: hidden;
}

.first-launch-dialog::before {
  content: "";
  position: absolute;
  inset: 0;
  background:
    radial-gradient(circle at 8% 6%, rgba(0, 174, 236, 0.08), transparent 44%),
    radial-gradient(circle at 92% 10%, rgba(239, 68, 68, 0.06), transparent 40%);
  pointer-events: none;
  z-index: 0;
}

.first-launch-header {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 22px 24px 16px;
  border-bottom: 1px solid var(--panel-border-soft);
}

.first-launch-logo {
  flex: 0 0 auto;
  width: 56px;
  height: 56px;
  padding: 8px;
  display: grid;
  place-items: center;
  border-radius: 16px;
  border: 1px solid var(--panel-border-soft);
  background: var(--panel-card-bg);
  box-shadow:
    -4px 6px 16px rgba(0, 174, 236, 0.14),
    4px 6px 16px rgba(239, 68, 68, 0.12);
}

.first-launch-logo-image {
  width: 100%;
  height: 100%;
  object-fit: contain;
}

.first-launch-head-meta {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.first-launch-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.first-launch-title {
  margin: 0;
  font-size: 19px;
  font-weight: 800;
  color: var(--heading-text);
  line-height: 1.25;
}

.first-launch-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid rgba(37, 99, 235, 0.28);
  background: rgba(37, 99, 235, 0.1);
  color: #2563eb;
  font-size: 11px;
  font-weight: 650;
}

.first-launch-subtitle {
  margin: 0;
  font-size: 12.5px;
  color: var(--muted-text);
  line-height: 1.5;
}

.first-launch-list {
  position: relative;
  z-index: 1;
  margin: 0;
  padding: 18px 24px;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 14px;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgba(148, 163, 184, 0.36) transparent;
}

.first-launch-item {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 14px;
  border: 1px solid var(--panel-border-soft);
  background: var(--panel-card-bg);
}

.first-launch-item-icon {
  flex: 0 0 auto;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  display: inline-grid;
  place-items: center;
}

.first-launch-item-icon svg {
  width: 18px;
  height: 18px;
}

.first-launch-item-icon.is-free {
  background: rgba(16, 185, 129, 0.12);
  color: #10b981;
}

.first-launch-item-icon.is-local {
  background: rgba(37, 99, 235, 0.12);
  color: #2563eb;
}

.first-launch-item-icon.is-privacy {
  background: rgba(0, 174, 236, 0.12);
  color: #00aeec;
}

.first-launch-item-icon.is-copyright {
  background: rgba(245, 158, 11, 0.13);
  color: #d97706;
}

.first-launch-item-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.first-launch-item-title {
  font-size: 13.5px;
  font-weight: 700;
  color: var(--heading-text);
  line-height: 1.3;
}

.first-launch-item-desc {
  margin: 0;
  font-size: 12.5px;
  color: var(--muted-text);
  line-height: 1.58;
}

.first-launch-footer {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 24px 18px;
  border-top: 1px solid var(--panel-border-soft);
  flex-wrap: wrap;
}

.first-launch-link-btn {
  appearance: none;
  border: none;
  background: transparent;
  padding: 4px 2px;
  color: var(--muted-text);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: color 0.16s ease;
}

.first-launch-link-btn:hover {
  color: #2563eb;
}

.first-launch-confirm-btn {
  appearance: none;
  height: 36px;
  padding: 0 22px;
  border: none;
  border-radius: 999px;
  background: #2563eb;
  color: #ffffff;
  font-size: 13px;
  font-weight: 700;
  cursor: pointer;
  box-shadow: 0 8px 20px rgba(37, 99, 235, 0.24);
  transition: background-color 0.16s ease, transform 0.16s ease, box-shadow 0.16s ease;
}

.first-launch-confirm-btn:hover {
  background: #1d4ed8;
  box-shadow: 0 10px 24px rgba(37, 99, 235, 0.3);
  transform: translateY(-1px);
}

.first-launch-confirm-btn:active {
  transform: translateY(0);
}
</style>
