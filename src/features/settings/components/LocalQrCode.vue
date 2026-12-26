<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import QRCode from "qrcode";

const props = defineProps<{
  value: string;
  size?: number;
}>();

const canvasRef = ref<HTMLCanvasElement | null>(null);
const error = ref("");

async function renderQrCode() {
  if (!canvasRef.value || !props.value) return;

  error.value = "";

  try {
    await QRCode.toCanvas(canvasRef.value, props.value, {
      width: props.size ?? 220,
      margin: 2,
      color: {
        dark: "#0f1728",
        light: "#ffffff"
      }
    });
  } catch (err) {
    error.value = String(err);
  }
}

watch(() => props.value, () => {
  void renderQrCode();
});

onMounted(() => {
  void renderQrCode();
});
</script>

<template>
  <div class="local-qr-shell">
    <canvas ref="canvasRef" class="local-qr-canvas"></canvas>
    <p v-if="error" class="content-tip">{{ error }}</p>
  </div>
</template>
