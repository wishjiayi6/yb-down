<script setup lang="ts">
defineProps<{
  visible: boolean;
  dragging: boolean;
  dialogStyle: Record<string, string>;
  loginWindowOpening: boolean;
  onClose: () => void;
  onStartDrag: (event: PointerEvent) => void;
  onOpenVerificationWindow: () => void;
  onOpenAccountLogin: () => void;
  onOpenCookieImport: () => void;
}>();
</script>

<template>
  <div v-if="visible" class="youtube-verify-dialog-backdrop" @click="onClose"></div>
  <div v-if="visible" class="youtube-verify-dialog-layer">
    <section
      class="youtube-verify-dialog"
      :class="{ dragging }"
      :style="dialogStyle"
      role="dialog"
      aria-modal="true"
      aria-labelledby="youtube-verify-title"
    >
      <button
        class="youtube-verify-dialog-close"
        type="button"
        aria-label="关闭验证提示"
        @click="onClose"
      >
        ×
      </button>
      <div class="youtube-verify-dialog-copy" @pointerdown.prevent="onStartDrag">
        <strong id="youtube-verify-title">检测到 YouTube 人机验证</strong>
        <span>打开验证窗口进行验证，或者登录Youtube账号，也可以直接导入 Cookie，完成后可继续下载</span>
      </div>
      <div class="youtube-verify-dialog-actions">
        <button class="primary-btn" type="button" @click="onOpenVerificationWindow">
          打开验证窗口
        </button>
        <button
          class="ghost-btn"
          type="button"
          :disabled="loginWindowOpening"
          @click="onOpenAccountLogin"
        >
          {{ loginWindowOpening ? "打开中..." : "登录Youtube账号" }}
        </button>
        <button
          class="ghost-btn"
          type="button"
          @click="onOpenCookieImport"
        >
          cookie导入
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.youtube-verify-dialog-backdrop {
  position: fixed;
  inset: 0;
  z-index: 39;
  background: rgba(7, 12, 20, 0.18);
}

.youtube-verify-dialog-layer {
  position: fixed;
  inset: 0;
  z-index: 40;
  display: grid;
  place-items: center;
  padding: 24px;
  pointer-events: none;
}

.youtube-verify-dialog {
  position: fixed;
  width: min(420px, calc(100vw - 24px));
  padding: 14px 16px 14px;
  border: 1px solid rgba(220, 74, 57, 0.22);
  border-radius: 0;
  background: linear-gradient(180deg, rgba(255, 251, 249, 0.98), rgba(255, 246, 243, 0.98));
  box-shadow: 0 28px 72px rgba(38, 11, 7, 0.18);
  pointer-events: auto;
}

.youtube-verify-dialog.dragging {
  user-select: none;
}

.youtube-verify-dialog-close {
  position: absolute;
  top: 12px;
  right: 12px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 38px;
  height: 38px;
  border: 1px solid rgba(142, 45, 31, 0.16);
  border-radius: 0;
  background: rgba(255, 255, 255, 0.82);
  color: #8e2d1f;
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
  transition: background-color 0.2s ease, border-color 0.2s ease, transform 0.2s ease;
}

.youtube-verify-dialog-close:hover {
  background: rgba(255, 255, 255, 0.96);
  border-color: rgba(142, 45, 31, 0.28);
  transform: translateY(-1px);
}

.youtube-verify-dialog-copy {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 0 44px 2px 0;
  margin-bottom: 2px;
  cursor: move;
  text-align: center;
  align-items: center;
}

.youtube-verify-dialog-copy strong {
  color: #c72612;
  font-size: 20px;
  font-weight: 800;
  line-height: 1.18;
  width: 100%;
}

.youtube-verify-dialog-copy span {
  color: #7a514a;
  font-size: 13px;
  line-height: 1.45;
}

.youtube-verify-dialog-actions {
  display: flex;
  justify-content: center;
  gap: 8px;
  margin-top: 10px;
}

.youtube-verify-dialog-actions .primary-btn,
.youtube-verify-dialog-actions .ghost-btn {
  min-width: 104px;
  min-height: 32px;
  padding: 7px 12px;
  border-radius: 0;
  font-size: 12px;
  font-weight: 700;
  line-height: 1.2;
}

@media (max-width: 900px) {
  .youtube-verify-dialog {
    width: min(400px, calc(100vw - 20px));
    padding: 14px;
  }

  .youtube-verify-dialog-copy strong {
    font-size: 18px;
  }

  .youtube-verify-dialog-copy span {
    font-size: 12px;
  }

  .youtube-verify-dialog-actions {
    flex-direction: column;
  }

  .youtube-verify-dialog-actions .primary-btn,
  .youtube-verify-dialog-actions .ghost-btn {
    width: 100%;
  }
}
</style>
