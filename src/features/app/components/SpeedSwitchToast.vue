<script setup lang="ts">
defineProps<{
  message: string;
}>();
</script>

<template>
  <Transition name="speed-toast-fade">
    <div v-if="message" class="speed-switch-toast" role="status" aria-live="polite">
      <svg viewBox="0 0 24 24" class="speed-switch-toast-icon" aria-hidden="true">
        <circle cx="12" cy="12" r="9.5" class="speed-toast-circle"></circle>
        <path d="M8.2 12.4l2.5 2.5 5.2-5.4"></path>
      </svg>
      <span>{{ message }}</span>
    </div>
  </Transition>
</template>

<style scoped>
.speed-switch-toast {
  position: fixed;
  top: 56px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 120;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 9px 16px;
  border-radius: 999px;
  border: 1px solid rgba(16, 185, 129, 0.34);
  background: rgba(15, 23, 42, 0.9);
  color: #f8fafc;
  font-size: 13px;
  font-weight: 600;
  line-height: 1.3;
  box-shadow: 0 12px 30px rgba(15, 23, 42, 0.24);
  backdrop-filter: blur(12px);
  pointer-events: none;
}

.speed-switch-toast-icon {
  width: 16px;
  height: 16px;
  flex: 0 0 auto;
  fill: none;
  stroke: #34d399;
  stroke-width: 2.1;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.speed-switch-toast-icon .speed-toast-circle {
  fill: rgba(16, 185, 129, 0.16);
  stroke: #34d399;
  stroke-width: 1.6;
}

.speed-toast-fade-enter-active,
.speed-toast-fade-leave-active {
  transition: opacity 0.22s ease, transform 0.22s ease;
}

.speed-toast-fade-enter-from,
.speed-toast-fade-leave-to {
  opacity: 0;
  transform: translate(-50%, -8px);
}
</style>
