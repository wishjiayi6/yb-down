<script setup lang="ts">
export type EmptyStateTone = "blue" | "emerald" | "amber";
export type EmptyStateIcon =
  | "parse"
  | "download"
  | "completed"
  | "shield"
  | "history"
  | "logs"
  | "paused";

withDefaults(
  defineProps<{
    tone?: EmptyStateTone;
    icon?: EmptyStateIcon;
    title: string;
    description: string;
    inlineActionLabel?: string;
  }>(),
  {
    tone: "blue",
    icon: "parse"
  }
);

const emit = defineEmits<{
  (e: "inline-action"): void;
}>();
</script>

<template>
  <div class="minimal-empty-root">
    <!-- 元素一：单层温润轻量图标（52×52，无阴影、无动画） -->
    <div :class="['minimal-empty-icon', `tone-${tone}`]" aria-hidden="true">
      <svg v-if="icon === 'parse'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="11" cy="11" r="7" />
        <path d="m20 20-3.8-3.8" />
      </svg>

      <svg v-else-if="icon === 'download'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
        <polyline points="7 10 12 15 17 10" />
        <line x1="12" y1="15" x2="12" y2="3" />
      </svg>

      <svg v-else-if="icon === 'completed'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="9" />
        <path d="m8.5 12.2 2.4 2.4 4.8-5.1" />
      </svg>

      <svg v-else-if="icon === 'shield'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <path d="M12 3 19 6v5.5c0 4.6-3 8.5-7 10-4-1.5-7-5.4-7-10V6l7-3Z" />
        <path d="m9 12.2 2 2 4.2-4.4" />
      </svg>

      <svg v-else-if="icon === 'history'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="9" />
        <polyline points="12 7 12 12 15.5 14" />
      </svg>

      <svg v-else-if="icon === 'paused'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="9" />
        <line x1="10" y1="9" x2="10" y2="15" />
        <line x1="14" y1="9" x2="14" y2="15" />
      </svg>

      <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
        <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
        <polyline points="14 2 14 8 20 8" />
        <line x1="8.5" y1="13" x2="15.5" y2="13" />
        <line x1="8.5" y1="17" x2="13" y2="17" />
      </svg>
    </div>

    <!-- 元素二：克制客观的单行主标题 -->
    <p class="minimal-empty-title">{{ title }}</p>

    <!-- 元素三：极轻单行辅助句（必要时句末附轻量纯文字链） -->
    <p class="minimal-empty-desc">
      <span>{{ description }}</span>
      <button
        v-if="inlineActionLabel"
        type="button"
        class="minimal-empty-inline-link"
        @click="emit('inline-action')"
      >
        {{ inlineActionLabel }}
      </button>
    </p>
  </div>
</template>

<style scoped>
.minimal-empty-root {
  flex: 1 1 auto;
  width: 100%;
  min-height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 20px 20px 32px;
  text-align: center;
  box-sizing: border-box;
  user-select: none;
}

.minimal-empty-icon {
  width: 52px;
  height: 52px;
  flex: 0 0 52px;
  border-radius: 15px;
  display: grid;
  place-items: center;
}

.minimal-empty-icon svg {
  width: 24px;
  height: 24px;
}

.minimal-empty-icon.tone-blue {
  background: rgba(59, 130, 246, 0.07);
  border: 1px solid rgba(59, 130, 246, 0.1);
  color: rgba(59, 130, 246, 0.8);
}

.minimal-empty-icon.tone-emerald {
  background: rgba(16, 185, 129, 0.07);
  border: 1px solid rgba(16, 185, 129, 0.12);
  color: #34d399;
}

.minimal-empty-icon.tone-amber {
  background: rgba(245, 158, 11, 0.08);
  border: 1px solid rgba(245, 158, 11, 0.14);
  color: #f59e0b;
}

.minimal-empty-title {
  margin: 14px 0 0;
  font-size: 14.5px;
  font-weight: 500;
  line-height: 1.45;
  color: color-mix(in srgb, var(--heading-text, #57534e) 82%, var(--muted-text, #57534e));
}

.minimal-empty-desc {
  margin: 6px 0 0;
  max-width: 420px;
  font-size: 12.5px;
  font-weight: 400;
  line-height: 1.6;
  color: var(--muted-text, #a8a29e);
  text-wrap: balance;
}

.minimal-empty-inline-link {
  border: none;
  background: transparent;
  padding: 0 2px;
  margin-left: 2px;
  font-size: inherit;
  font-weight: 500;
  color: #3b82f6;
  cursor: pointer;
  transition: color 0.16s ease, opacity 0.16s ease;
}

.minimal-empty-inline-link:hover {
  color: #2563eb;
  text-decoration: underline;
  text-underline-offset: 2px;
}

:global([data-theme-background="light"]) .minimal-empty-title {
  color: #57534e;
}

:global([data-theme-background="light"]) .minimal-empty-desc {
  color: #a8a29e;
}

:global([data-theme-background="dark"]) .minimal-empty-icon.tone-blue {
  background: rgba(96, 165, 250, 0.1);
  border-color: rgba(96, 165, 250, 0.16);
  color: #60a5fa;
}

:global([data-theme-background="dark"]) .minimal-empty-inline-link {
  color: #60a5fa;
}
</style>
