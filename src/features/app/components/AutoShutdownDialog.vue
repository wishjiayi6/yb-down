<script setup lang="ts">
defineProps<{
  visible: boolean;
  seconds: number;
  onCancel: () => void;
  onExecuteNow: () => void;
}>();
</script>

<template>
  <div
    v-if="visible"
    class="confirm-backdrop"
    @click="onCancel"
  >
    <div class="confirm-panel auto-shutdown-dialog" @click.stop>
      <p class="task-title auto-shutdown-dialog-title">
        <span aria-hidden="true">⏻</span>
        <span>自动关机倒计时</span>
      </p>
      <p class="helper-text auto-shutdown-dialog-desc">
        所有下载任务已完成，系统将在
        <strong class="auto-shutdown-seconds">{{ seconds }}</strong>
        秒后自动关机。
      </p>
      <div class="inline-actions auto-shutdown-dialog-actions">
        <button type="button" class="primary-btn" @click="onCancel">取消关机</button>
        <button type="button" class="ghost-btn auto-shutdown-now-btn" @click="onExecuteNow">立即关机</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.auto-shutdown-dialog {
  width: min(420px, calc(100vw - 32px));
}

.auto-shutdown-dialog-title {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 18px;
  font-weight: 700;
}

.auto-shutdown-dialog-desc {
  margin-top: 12px;
  line-height: 1.6;
}

.auto-shutdown-seconds {
  color: #dc2626;
  font-size: 18px;
  margin: 0 2px;
}

.auto-shutdown-dialog-actions {
  justify-content: flex-end;
  gap: 10px;
  margin-top: 18px;
}

.auto-shutdown-now-btn {
  color: #dc2626;
  border-color: rgba(220, 38, 38, 0.28);
}
</style>
