<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useAttrs, watch, type CSSProperties } from "vue";

defineOptions({
  inheritAttrs: false
});

type SelectOption = {
  value: string;
  label: string;
  icon?: string;
};

const props = withDefaults(defineProps<{
  modelValue: string;
  options: SelectOption[];
  triggerOptions?: SelectOption[];
  disabled?: boolean;
  variant?: "default" | "inline";
  menuPlacement?: "down" | "up";
  valueAlign?: "center" | "start";
  menuOffsetX?: number;
}>(), {
  disabled: false,
  variant: "default",
  menuPlacement: "down",
  valueAlign: "center",
  menuOffsetX: 0
});

const emit = defineEmits<{
  "update:modelValue": [value: string];
}>();

const attrs = useAttrs();
const rootRef = ref<HTMLElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const open = ref(false);
const menuStyle = ref<CSSProperties>();
const menuClass = computed(() => attrs.class);

const MENU_STYLE_PROPERTIES = [
  "--select-menu-border",
  "--select-menu-bg",
  "--select-menu-shadow",
  "--select-menu-radius",
  "--select-option-radius",
  "--select-option-color",
  "--select-option-hover-bg",
  "--select-option-active-bg",
  "--select-inline-menu-border",
  "--select-inline-menu-bg",
  "--select-inline-menu-shadow",
  "--select-inline-menu-radius",
  "--select-inline-option-color",
  "--select-inline-option-hover-bg"
] as const;

const selectedLabel = computed(() => {
  const triggerOptions = props.triggerOptions?.length ? props.triggerOptions : props.options;
  return triggerOptions.find((option) => option.value === props.modelValue)?.label ?? triggerOptions[0]?.label ?? "";
});

const selectedOption = computed(() => {
  const triggerOptions = props.triggerOptions?.length ? props.triggerOptions : props.options;
  return triggerOptions.find((option) => option.value === props.modelValue) ?? triggerOptions[0] ?? null;
});

const triggerStyle = computed(() => {
  if (props.valueAlign !== "start") {
    return undefined;
  }

  const style: CSSProperties = {
    display: "flex",
    alignItems: "center",
    justifyContent: "flex-start",
    textAlign: "left",
    paddingLeft: "12px",
    paddingRight: "28px"
  };
  return style;
});

const valueStyle = computed(() => {
  if (props.valueAlign !== "start") {
    return undefined;
  }

  const style: CSSProperties = {
    width: "auto",
    padding: "0 20px 0 0",
    textAlign: "left",
    whiteSpace: "nowrap"
  };
  return style;
});

/**
 * 关闭菜单。
 */
function closeMenu() {
  open.value = false;
}

/**
 * 切换菜单。
 */
function toggleMenu() {
  if (props.disabled) return;
  open.value = !open.value;
}

/**
 * 选中选择选项。
 */
function selectOption(value: string) {
  emit("update:modelValue", value);
  closeMenu();
}

/**
 * 更新菜单位置。
 */
function updateMenuPosition() {
  if (!open.value) {
    return;
  }

  const root = rootRef.value;
  const menu = menuRef.value;
  const trigger = root?.querySelector(".centered-select-trigger") as HTMLElement | null;
  if (!root || !trigger || !menu) {
    return;
  }

  const triggerRect = trigger.getBoundingClientRect();
  const viewportMargin = 12;
  const triggerGap = 8;
  const viewportWidth = Math.max(window.innerWidth - viewportMargin * 2, 160);
  const menuWidth = Math.min(menu.offsetWidth || triggerRect.width, viewportWidth);
  const naturalHeight = menu.scrollHeight || menu.offsetHeight || 0;
  const left = Math.max(
    viewportMargin,
    Math.min(triggerRect.left + props.menuOffsetX, window.innerWidth - menuWidth - viewportMargin)
  );
  const spaceBelow = Math.max(80, window.innerHeight - triggerRect.bottom - triggerGap - viewportMargin);
  const spaceAbove = Math.max(80, triggerRect.top - triggerGap - viewportMargin);
  const openUpward = props.menuPlacement === "up";
  const availableHeight = openUpward ? spaceAbove : spaceBelow;
  const maxDropdownHeight = Math.min(availableHeight, 240);
  const renderedHeight = Math.min(naturalHeight, maxDropdownHeight);
  const top = openUpward
    ? Math.max(viewportMargin, triggerRect.top - renderedHeight - triggerGap)
    : triggerRect.bottom + triggerGap;
  const rootStyle = getComputedStyle(root);
  const resolvedStyle: Record<string, string> = {
    position: "fixed",
    left: `${left}px`,
    top: `${top}px`,
    zIndex: "2000",
    minWidth: `${Math.round(triggerRect.width)}px`,
    maxWidth: `${Math.round(viewportWidth)}px`,
    maxHeight: `${Math.floor(maxDropdownHeight)}px`
  };

  for (const property of MENU_STYLE_PROPERTIES) {
    const value = rootStyle.getPropertyValue(property).trim();
    if (value) {
      resolvedStyle[property] = value;
    }
  }

  menuStyle.value = resolvedStyle as CSSProperties;
}

/**
 * 处理document指针down。
 */
function handleDocumentPointerDown(event: PointerEvent) {
  const target = event.target as Node | null;
  if (
    !rootRef.value
    || (target && (rootRef.value.contains(target) || menuRef.value?.contains(target)))
  ) {
    return;
  }
  closeMenu();
}

/**
 * 处理escape。
 */
function handleEscape(event: KeyboardEvent) {
  if (event.key === "Escape") {
    closeMenu();
  }
}

function handleWindowScroll(event: Event) {
  if (menuRef.value && event.target instanceof Node && menuRef.value.contains(event.target)) {
    return;
  }
  updateMenuPosition();
}

let globalListenersAttached = false;

function attachGlobalListeners() {
  if (globalListenersAttached) return;
  globalListenersAttached = true;
  document.addEventListener("pointerdown", handleDocumentPointerDown);
  document.addEventListener("keydown", handleEscape);
  window.addEventListener("resize", updateMenuPosition);
  window.addEventListener("scroll", handleWindowScroll, true);
}

function detachGlobalListeners() {
  if (!globalListenersAttached) return;
  globalListenersAttached = false;
  document.removeEventListener("pointerdown", handleDocumentPointerDown);
  document.removeEventListener("keydown", handleEscape);
  window.removeEventListener("resize", updateMenuPosition);
  window.removeEventListener("scroll", handleWindowScroll, true);
}

onBeforeUnmount(() => {
  detachGlobalListeners();
});

watch(open, async (isOpen) => {
  if (!isOpen) {
    detachGlobalListeners();
    menuStyle.value = undefined;
    return;
  }
  attachGlobalListeners();

  await nextTick();
  updateMenuPosition();
});
</script>

<template>
  <div
    ref="rootRef"
    v-bind="attrs"
    class="centered-select"
    :class="[attrs.class, variant, `menu-${menuPlacement}`, `value-${valueAlign}`, { open, disabled }]"
  >
    <button
      type="button"
      class="centered-select-trigger"
      :disabled="disabled"
      :style="triggerStyle"
      @click="toggleMenu"
    >
      <span class="centered-select-value" :style="valueStyle">
        <span v-if="selectedOption?.icon" class="centered-select-option-content">
          <img :src="selectedOption.icon" :alt="`${selectedOption.label} logo`" class="centered-select-option-icon" />
          <span class="centered-select-option-label">{{ selectedLabel }}</span>
        </span>
        <span v-else>{{ selectedLabel }}</span>
      </span>
      <span class="centered-select-caret" aria-hidden="true"></span>
    </button>

  </div>
  <Teleport to="body">
    <div
      v-if="open"
      ref="menuRef"
      class="centered-select-menu"
      :class="[menuClass, variant, `menu-${menuPlacement}`]"
      :style="menuStyle"
    >
      <button
        v-for="option in options"
        :key="option.value"
        type="button"
        class="centered-select-option"
        :class="[variant, { active: option.value === modelValue }]"
        @click="selectOption(option.value)"
      >
        <span class="centered-select-option-content">
          <img v-if="option.icon" :src="option.icon" :alt="`${option.label} logo`" class="centered-select-option-icon" />
          <span class="centered-select-option-label">{{ option.label }}</span>
        </span>
      </button>
    </div>
  </Teleport>
</template>

<style scoped>
.centered-select {
  position: relative;
  width: 100%;
  --select-trigger-border: rgba(255, 255, 255, 0.2);
  --select-trigger-bg: rgba(255, 255, 255, 0.12);
  --select-trigger-color: #ffffff;
  --select-trigger-radius: 12px;
  --select-trigger-hover-bg: rgba(255, 255, 255, 0.18);
  --select-trigger-hover-border: rgba(255, 255, 255, 0.4);
  --select-trigger-focus-border: #3ba0e9;
  --select-trigger-focus-bg: rgba(255, 255, 255, 0.15);
  --select-trigger-focus-ring: rgba(59, 160, 233, 0.25);
  --select-inline-color: #161616;
  --select-inline-hover-color: #000000;
  --select-inline-caret: rgba(22, 22, 22, 0.45);
  --select-menu-border: rgba(255, 255, 255, 0.18);
  --select-menu-bg: #1e2028;
  --select-menu-radius: 14px;
  --select-menu-shadow: 0 18px 36px rgba(0, 0, 0, 0.35);
  --select-option-radius: 10px;
  --select-option-color: #ffffff;
  --select-option-hover-bg: rgba(255, 255, 255, 0.12);
  --select-option-active-bg: var(--select-option-hover-bg);
  --select-inline-trigger-bg: transparent;
  --select-inline-trigger-border: transparent;
  --select-inline-trigger-radius: 999px;
  --select-inline-trigger-padding: 6px 32px 6px 12px;
  --select-inline-trigger-shadow: none;
  --select-inline-trigger-hover-bg: transparent;
  --select-inline-trigger-hover-border: transparent;
  --select-inline-trigger-focus-bg: transparent;
  --select-inline-trigger-focus-ring: rgba(28, 95, 193, 0.12);
  --select-inline-menu-border: rgba(24, 36, 56, 0.1);
  --select-inline-menu-bg: rgba(255, 255, 255, 0.96);
  --select-inline-menu-radius: 16px;
  --select-inline-menu-shadow: 0 22px 44px rgba(18, 28, 45, 0.18);
  --select-inline-option-color: #1a1a1a;
  --select-inline-option-hover-bg: rgba(22, 27, 35, 0.08);
}

.centered-select-trigger {
  width: 100%;
  min-height: 46px;
  padding: 10px 20px;
  display: grid;
  place-items: center;
  position: relative;
  border: 1px solid var(--select-trigger-border);
  border-radius: var(--select-trigger-radius);
  background: var(--select-trigger-bg);
  color: var(--select-trigger-color);
  font: inherit;
  font-weight: 500;
  text-align: center;
  cursor: pointer;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.2);
  transition: all 0.25s cubic-bezier(0.4, 0, 0.2, 1);
}

.centered-select-trigger:hover {
  background: var(--select-trigger-hover-bg);
  border-color: var(--select-trigger-hover-border);
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.3);
}

.centered-select-trigger:focus-visible {
  outline: none;
  border-color: var(--select-trigger-focus-border);
  background: var(--select-trigger-focus-bg);
  box-shadow: 0 0 0 3px var(--select-trigger-focus-ring);
}

.centered-select.disabled .centered-select-trigger {
  opacity: 0.6;
  cursor: not-allowed;
}

.centered-select.inline {
  width: auto;
  min-width: 0;
}

.centered-select.inline .centered-select-trigger {
  width: auto;
  min-height: auto;
  padding: var(--select-inline-trigger-padding);
  justify-content: center;
  border: 1px solid var(--select-inline-trigger-border);
  border-radius: var(--select-inline-trigger-radius);
  background: var(--select-inline-trigger-bg);
  color: var(--select-inline-color);
  font-weight: 500;
  box-shadow: var(--select-inline-trigger-shadow);
}

.centered-select.inline .centered-select-trigger:hover {
  background: var(--select-inline-trigger-hover-bg);
  border-color: var(--select-inline-trigger-hover-border);
  box-shadow: var(--select-inline-trigger-shadow);
  color: var(--select-inline-hover-color);
}

.centered-select.inline .centered-select-trigger:focus-visible {
  background: var(--select-inline-trigger-focus-bg);
  border-color: var(--select-inline-trigger-hover-border);
  box-shadow: 0 0 0 3px var(--select-inline-trigger-focus-ring);
}

.centered-select.inline .centered-select-value {
  width: 100%;
  padding: 0;
  text-align: center;
  white-space: nowrap;
}

.centered-select.inline .centered-select-caret {
  right: 6px;
  width: 8px;
  height: 8px;
  border-right-width: 1.5px;
  border-bottom-width: 1.5px;
  border-color: var(--select-inline-caret);
}

.centered-select-menu.inline {
  left: 0;
  right: auto;
  min-width: 0;
  width: max-content;
  max-width: calc(100vw - 24px);
  gap: 0;
  padding: 6px 0;
  border: 1px solid var(--select-inline-menu-border);
  border-radius: var(--select-inline-menu-radius);
  background: var(--select-inline-menu-bg);
  box-shadow: var(--select-inline-menu-shadow);
  backdrop-filter: blur(12px);
}

.centered-select-option.inline {
  min-height: 46px;
  padding: 10px 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  position: relative;
  border-radius: 0;
  color: var(--select-inline-option-color);
  text-align: center;
  white-space: normal;
}

.centered-select-option.inline .centered-select-option-label {
  position: static;
  transform: none;
  display: block;
  text-align: center;
  white-space: normal;
  overflow-wrap: anywhere;
}

.centered-select-option.inline:hover,
.centered-select-option.inline.active {
  background: var(--select-inline-option-hover-bg);
}

.centered-select.value-start .centered-select-trigger {
  display: flex !important;
  align-items: center !important;
  justify-content: flex-start !important;
  text-align: left !important;
}

.centered-select.value-start .centered-select-value {
  width: auto !important;
  padding: 0 20px 0 0 !important;
  text-align: left !important;
  white-space: nowrap;
}

.centered-select-value {
  width: 100%;
  padding: 0 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  line-height: 1.4;
  min-height: 24px;
}

.centered-select-caret {
  position: absolute;
  right: 16px;
  top: 50%;
  width: 10px;
  height: 10px;
  border-right: 2px solid rgba(255, 255, 255, 0.8);
  border-bottom: 2px solid rgba(255, 255, 255, 0.8);
  transform: translateY(-65%) rotate(45deg);
  transition: transform 0.2s ease;
  pointer-events: none;
}

.centered-select.open .centered-select-caret {
  transform: translateY(-35%) rotate(-135deg);
}

.centered-select-menu {
  position: fixed;
  left: 0;
  top: 0;
  z-index: 20;
  display: grid;
  gap: 6px;
  padding: 8px;
  width: max-content;
  max-width: calc(100vw - 24px);
  overflow-y: auto;
  overscroll-behavior: contain;
  scrollbar-width: thin;
  box-sizing: border-box;
  border: 1px solid var(--select-menu-border);
  border-radius: var(--select-menu-radius);
  background: var(--select-menu-bg);
  box-shadow: var(--select-menu-shadow);
}

.centered-select-option {
  width: 100%;
  min-height: 40px;
  padding: 8px 12px;
  display: flex;
  align-items: center;
  justify-content: center;
  position: relative;
  border: none;
  border-radius: var(--select-option-radius);
  background: transparent;
  color: var(--select-option-color);
  font: inherit;
  text-align: center;
  cursor: pointer;
  transition: background 0.18s ease, color 0.18s ease;
}

.centered-select-option-content {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 24px;
}

.centered-select-option-icon {
  width: 18px;
  height: 18px;
  flex: 0 0 18px;
  object-fit: contain;
}

.centered-select-option-label {
  display: block;
  white-space: normal;
  overflow-wrap: anywhere;
  pointer-events: none;
  line-height: 1.4;
}

.centered-select-option:hover {
  background: var(--select-option-hover-bg);
}

.centered-select-option.active {
  background: var(--select-option-active-bg);
}
</style>
