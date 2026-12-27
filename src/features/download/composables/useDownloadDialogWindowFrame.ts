import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import { getCurrentWindow } from "../../../shared/tauri/window";

const VISIBLE_DRAG_EDGE = 96;

const LIGHT_CUSTOM_THEME_PALETTES = new Set([
  "sky",
  "mint",
  "pearl",
  "dawn",
  "cream",
  "lavender",
  "glacier",
  "sand",
  "sage",
  "linen",
  "slate",
  "blush",
  "coral",
  "apricot",
  "matcha",
  "peach",
  "lemon",
  "lilac",
  "aqua",
  "oat"
]);

export interface UseDownloadDialogWindowFrameOptions {
  isOpen: () => boolean;
  isWindowMode: () => boolean;
  onFocus: () => void;
  titleEditorRef: Ref<HTMLTextAreaElement | null>;
}

/**
 * 管理下载预览弹窗的定位、拖拽、视口约束与主题背景同步。
 */
export function useDownloadDialogWindowFrame(options: UseDownloadDialogWindowFrameOptions) {
  const dialogRef = ref<HTMLElement | null>(null);
  const position = ref({ x: 0, y: 0 });
  const dragging = ref(false);
  const themeBackground = ref("dark");
  const themeCustomPalette = ref("");

  let dragPointerId: number | null = null;
  let dragOffsetX = 0;
  let dragOffsetY = 0;
  let themeObserver: MutationObserver | null = null;

  const dialogStyle = computed(() => (
    options.isWindowMode()
      ? {}
      : {
          left: `${position.value.x}px`,
          top: `${position.value.y}px`
        }
  ));

  const isLightTheme = computed(() => themeBackground.value === "light");
  const isCustomLightTheme = computed(() => (
    themeBackground.value === "custom" && LIGHT_CUSTOM_THEME_PALETTES.has(themeCustomPalette.value)
  ));
  const isCustomDarkTheme = computed(() => (
    themeBackground.value === "custom" && !LIGHT_CUSTOM_THEME_PALETTES.has(themeCustomPalette.value)
  ));

  function clampPosition(nextX: number, nextY: number) {
    const dialog = dialogRef.value;
    const dialogWidth = dialog?.offsetWidth ?? 860;
    const dialogHeight = dialog?.offsetHeight ?? 640;
    const minX = Math.min(24, VISIBLE_DRAG_EDGE - dialogWidth);
    const minY = Math.min(24, VISIBLE_DRAG_EDGE - dialogHeight);
    const maxX = Math.max(24, window.innerWidth - VISIBLE_DRAG_EDGE);
    const maxY = Math.max(24, window.innerHeight - VISIBLE_DRAG_EDGE);

    return {
      x: Math.min(Math.max(minX, nextX), maxX),
      y: Math.min(Math.max(minY, nextY), maxY)
    };
  }

  function keepDialogInView() {
    position.value = clampPosition(position.value.x, position.value.y);
  }

  async function centerDialog() {
    await nextTick();

    const dialog = dialogRef.value;
    if (!dialog) return;

    position.value = clampPosition(
      Math.round((window.innerWidth - dialog.offsetWidth) / 2),
      Math.round((window.innerHeight - dialog.offsetHeight) / 2)
    );
  }

  function handlePointerMove(event: PointerEvent) {
    if (!dragging.value || event.pointerId !== dragPointerId) return;

    position.value = clampPosition(
      event.clientX - dragOffsetX,
      event.clientY - dragOffsetY
    );
  }

  function stopDragging() {
    if (dragPointerId !== null) {
      try {
        dialogRef.value?.releasePointerCapture?.(dragPointerId);
      } catch {
        // Ignore if pointer capture was already released.
      }
    }
    dragging.value = false;
    dragPointerId = null;
  }

  function handlePointerUp(event: PointerEvent) {
    if (event.pointerId !== dragPointerId) return;
    stopDragging();
  }

  function handleDragStart(event: PointerEvent) {
    options.onFocus();

    const target = event.target as HTMLElement | null;
    if (!target) return;

    if (!target.closest(".hero-title-editor")) {
      options.titleEditorRef.value?.blur();
    }

    if (event.button !== 0) {
      return;
    }

    if (target.closest("button, input, select, option, label, a, textarea")) {
      return;
    }

    if (options.isWindowMode()) {
      if (!target.closest(".dialog-drag-region")) {
        return;
      }
      void getCurrentWindow().startDragging();
      event.preventDefault();
      return;
    }

    const dialog = dialogRef.value;
    if (!dialog) return;

    const rect = dialog.getBoundingClientRect();
    dragging.value = true;
    dragPointerId = event.pointerId;
    dragOffsetX = event.clientX - rect.left;
    dragOffsetY = event.clientY - rect.top;
    dialog.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  }

  function handleWindowResize() {
    position.value = clampPosition(position.value.x, position.value.y);
  }

  function syncThemeBackground() {
    themeBackground.value = document.documentElement.dataset.themeBackground || "dark";
    themeCustomPalette.value = document.documentElement.dataset.themeCustomPalette || "";
  }

  watch(
    () => [themeBackground.value, themeCustomPalette.value],
    async () => {
      if (!options.isOpen()) {
        return;
      }
      await nextTick();
    }
  );

  onMounted(() => {
    syncThemeBackground();
    themeObserver = new MutationObserver(syncThemeBackground);
    themeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme-background", "data-theme-custom-palette"]
    });
    if (!options.isWindowMode()) {
      window.addEventListener("pointermove", handlePointerMove);
      window.addEventListener("pointerup", handlePointerUp);
      window.addEventListener("pointercancel", handlePointerUp);
      window.addEventListener("resize", handleWindowResize);
    }
    if (options.isOpen() && !options.isWindowMode()) {
      void centerDialog();
    }
  });

  onBeforeUnmount(() => {
    themeObserver?.disconnect();
    if (!options.isWindowMode()) {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
      window.removeEventListener("pointercancel", handlePointerUp);
      window.removeEventListener("resize", handleWindowResize);
    }
  });

  return {
    dialogRef,
    dragging,
    dialogStyle,
    isLightTheme,
    isCustomLightTheme,
    isCustomDarkTheme,
    keepDialogInView,
    centerDialog,
    handleDragStart
  };
}
