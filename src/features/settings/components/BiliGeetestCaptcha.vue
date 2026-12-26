<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";

declare global {
  interface Window {
    initGeetest?: (
      config: Record<string, unknown>,
      callback: (captcha: GeetestCaptcha) => void
    ) => void;
  }
}

interface GeetestValidateResult {
  geetest_challenge?: string;
  geetest_validate?: string;
  geetest_seccode?: string;
}

interface GeetestCaptcha {
  appendTo: (element: HTMLElement | string) => void;
  onReady: (callback: () => void) => void;
  onSuccess: (callback: () => void) => void;
  onError?: (callback: () => void) => void;
  getValidate: () => GeetestValidateResult | undefined;
  reset: () => void;
  destroy?: () => void;
}

const props = defineProps<{
  gt: string;
  challenge: string;
  onSuccess: (payload: { validate: string; seccode: string }) => void;
  onError: (message: string) => void;
}>();

const containerRef = ref<HTMLElement | null>(null);
const loading = ref(false);

let captchaInstance: GeetestCaptcha | null = null;
let initSequence = 0;

/**
 * 清理当前已加载的极验实例和容器内容。
 */
function cleanupCaptcha() {
  captchaInstance?.destroy?.();
  captchaInstance = null;
  if (containerRef.value) {
    containerRef.value.innerHTML = "";
  }
}

/**
 * 加载极验脚本，若失败会移除失败节点以便下次点击刷新可重新加载。
 */
function loadScript() {
  return new Promise<void>((resolve, reject) => {
    if (window.initGeetest) {
      resolve();
      return;
    }

    const existing = document.querySelector<HTMLScriptElement>("script[data-geetest='true']");
    if (existing) {
      if (existing.dataset.geetestState === "loading") {
        existing.addEventListener("load", () => resolve(), { once: true });
        existing.addEventListener(
          "error",
          () => {
            existing.remove();
            reject(new Error("加载极验验证脚本失败，请检查网络后点击刷新重试"));
          },
          { once: true }
        );
        return;
      }
      existing.remove();
    }

    const script = document.createElement("script");
    script.src = "https://static.geetest.com/static/tools/gt.js";
    script.async = true;
    script.dataset.geetest = "true";
    script.dataset.geetestState = "loading";
    script.onload = () => {
      script.dataset.geetestState = "loaded";
      resolve();
    };
    script.onerror = () => {
      script.remove();
      reject(new Error("加载极验验证脚本失败，请检查网络后点击刷新重试"));
    };
    document.head.appendChild(script);
  });
}

async function initCaptcha() {
  if (!props.gt || !props.challenge || !containerRef.value) return;

  const seq = ++initSequence;
  loading.value = true;
  cleanupCaptcha();

  try {
    await loadScript();
    if (seq !== initSequence || !containerRef.value) return;
    if (!window.initGeetest) {
      throw new Error("极验验证脚本未正确初始化，请点击刷新重试");
    }

    await new Promise<void>((resolve, reject) => {
      window.initGeetest?.(
        {
          gt: props.gt,
          challenge: props.challenge,
          offline: false,
          new_captcha: true,
          product: "embed",
          width: "100%"
        },
        (captcha) => {
          if (seq !== initSequence || !containerRef.value) {
            captcha.destroy?.();
            resolve();
            return;
          }
          captchaInstance = captcha;
          captcha.appendTo(containerRef.value as HTMLElement);
          captcha.onReady(() => resolve());
          captcha.onSuccess(() => {
            if (seq !== initSequence) return;
            const result = captcha.getValidate();
            if (!result?.geetest_validate || !result.geetest_seccode) {
              props.onError("极验验证结果为空，请重新验证");
              return;
            }

            props.onSuccess({
              validate: result.geetest_validate,
              seccode: result.geetest_seccode
            });
          });
          captcha.onError?.(() => reject(new Error("极验验证初始化失败，请点击刷新重试")));
        }
      );
    });
  } catch (error) {
    if (seq === initSequence) {
      props.onError(error instanceof Error ? error.message : String(error));
    }
  } finally {
    if (seq === initSequence) {
      loading.value = false;
    }
  }
}

watch(
  () => `${props.gt}:${props.challenge}`,
  () => {
    void initCaptcha();
  }
);

onMounted(() => {
  void initCaptcha();
});

onBeforeUnmount(() => {
  initSequence += 1;
  cleanupCaptcha();
});
</script>

<template>
  <div class="geetest-shell">
    <p v-if="loading" class="section-label">正在加载极验验证...</p>
    <div ref="containerRef" class="geetest-container"></div>
  </div>
</template>
