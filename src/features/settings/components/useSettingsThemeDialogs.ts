import { convertFileSrc } from "../../../shared/tauri/window";
import { onBeforeUnmount, watch, type ComputedRef, type Ref } from "vue";
import { chooseThemeBackgroundImage } from "../../../shared/tauri/filesystem";
import type {
  CustomThemePreset,
  ThemeBackgroundImageFit,
  ThemeBackgroundImagePositionX,
  ThemeBackgroundImagePositionY,
  ThemeBackgroundImageSource,
  ThemeBackgroundMode
} from "../../downloader/types";
import { customThemePresetOptions } from "./settingsPageOptions";

export type ThemePresetDialogKey = "theme-color" | "theme-image";

export interface SettingsThemeDialogsProps {
  customThemePreset: CustomThemePreset;
  customThemeBackgroundSource: ThemeBackgroundImageSource;
  customThemeBackgroundLocalPath: string;
  customThemeBackgroundRemoteUrl: string;
  customThemeBackgroundFit: ThemeBackgroundImageFit;
  customThemeBackgroundPositionX: ThemeBackgroundImagePositionX;
  customThemeBackgroundPositionY: ThemeBackgroundImagePositionY;
  customThemeBackgroundPositionXPercent: number;
  customThemeBackgroundPositionYPercent: number;
  onUpdateThemeBackground: (value: ThemeBackgroundMode) => void;
  onUpdateCustomThemePreset: (value: CustomThemePreset) => void;
  onUpdateCustomThemeBackgroundSource: (value: ThemeBackgroundImageSource) => void;
  onUpdateCustomThemeBackgroundLocalPath: (value: string) => void;
  onUpdateCustomThemeBackgroundRemoteUrl: (value: string) => void;
  onUpdateCustomThemeBackgroundFit: (value: ThemeBackgroundImageFit) => void;
  onUpdateCustomThemeBackgroundPositionX: (value: ThemeBackgroundImagePositionX) => void;
  onUpdateCustomThemeBackgroundPositionY: (value: ThemeBackgroundImagePositionY) => void;
  onUpdateCustomThemeBackgroundPositionXPercent: (value: number) => void;
  onUpdateCustomThemeBackgroundPositionYPercent: (value: number) => void;
  onClearCustomThemeBackground: () => void;
}

export interface UseSettingsThemeDialogsContext {
  props: SettingsThemeDialogsProps;
  storageKey: string;
  themeColorDialogOpen: Ref<boolean>;
  themeColorPresetDraft: Ref<CustomThemePreset>;
  themeColorFilter: Ref<"all" | "dark" | "light">;
  themeColorSearch: Ref<string>;
  recentThemePresets: Ref<CustomThemePreset[]>;
  randomSelectableThemePresetOptions: ComputedRef<Array<(typeof customThemePresetOptions)[number]>>;
  themeImageDialogOpen: Ref<boolean>;
  themeImageSourceDraft: Ref<ThemeBackgroundImageSource>;
  themeImageLocalPathDraft: Ref<string>;
  themeImageRemoteUrlDraft: Ref<string>;
  themeImageFitDraft: Ref<ThemeBackgroundImageFit>;
  themeImagePositionXDraft: Ref<ThemeBackgroundImagePositionX>;
  themeImagePositionYDraft: Ref<ThemeBackgroundImagePositionY>;
  themeImagePositionXPercentDraft: Ref<number>;
  themeImagePositionYPercentDraft: Ref<number>;
  themeImagePickerLoading: Ref<boolean>;
  themeImageDialogError: Ref<string>;
  centerPresetDialog: (key: ThemePresetDialogKey) => Promise<void>;
  stopPresetDialogDraggingForKey: (key: ThemePresetDialogKey) => void;
}

export function useSettingsThemeDialogs(ctx: UseSettingsThemeDialogsContext) {
  const {
    props,
    storageKey,
    themeColorDialogOpen,
    themeColorPresetDraft,
    themeColorFilter,
    themeColorSearch,
    recentThemePresets,
    randomSelectableThemePresetOptions,
    themeImageDialogOpen,
    themeImageSourceDraft,
    themeImageLocalPathDraft,
    themeImageRemoteUrlDraft,
    themeImageFitDraft,
    themeImagePositionXDraft,
    themeImagePositionYDraft,
    themeImagePositionXPercentDraft,
    themeImagePositionYPercentDraft,
    themeImagePickerLoading,
    themeImageDialogError,
    centerPresetDialog,
    stopPresetDialogDraggingForKey
  } = ctx;

  function currentThemeBackgroundImageSummary() {
    if (props.customThemeBackgroundSource === "local") {
      return props.customThemeBackgroundLocalPath.trim() || "未选择本地图片";
    }
    return props.customThemeBackgroundRemoteUrl.trim() || "未填写网络图片地址";
  }

  function currentCustomThemePresetMeta() {
    return customThemePresetOptions.find((option) => option.value === props.customThemePreset) ?? customThemePresetOptions[0];
  }

  function currentThemeColorDraftMeta() {
    return customThemePresetOptions.find((option) => option.value === themeColorPresetDraft.value) ?? customThemePresetOptions[0];
  }

  function isAppliedThemeColor(value: CustomThemePreset) {
    return props.customThemePreset === value;
  }

  function isDraftThemeColor(value: CustomThemePreset) {
    return themeColorPresetDraft.value === value;
  }

  function loadRecentThemePresets() {
    try {
      const stored = window.localStorage.getItem(storageKey);
      if (!stored) {
        recentThemePresets.value = [];
        return;
      }
      const parsed = JSON.parse(stored) as unknown;
      if (!Array.isArray(parsed)) {
        recentThemePresets.value = [];
        return;
      }
      const validValues = new Set(customThemePresetOptions.map((option) => option.value));
      recentThemePresets.value = parsed
        .filter((item): item is CustomThemePreset => typeof item === "string" && validValues.has(item as CustomThemePreset))
        .slice(0, 8);
    } catch {
      recentThemePresets.value = [];
    }
  }

  function persistRecentThemePresets() {
    try {
      window.localStorage.setItem(storageKey, JSON.stringify(recentThemePresets.value));
    } catch {
      // Ignore storage failures and keep runtime value.
    }
  }

  function pushRecentThemePreset(value: CustomThemePreset) {
    recentThemePresets.value = [
      value,
      ...recentThemePresets.value.filter((item) => item !== value)
    ].slice(0, 8);
    persistRecentThemePresets();
  }

  function handleThemeBackgroundChange(value: ThemeBackgroundMode) {
    if (value === "custom") {
      openThemeColorDialog();
      return;
    }
    props.onUpdateThemeBackground(value);
  }

  let previousThemeBackgroundBeforePreview: string | undefined;
  let previousThemePaletteBeforePreview: string | undefined;
  let suppressNextDraftPreview = false;

  function restoreThemeColorPreviewIfNeeded() {
    if (previousThemeBackgroundBeforePreview !== undefined) {
      document.documentElement.dataset.themeBackground = previousThemeBackgroundBeforePreview;
      previousThemeBackgroundBeforePreview = undefined;
    }
    if (previousThemePaletteBeforePreview !== undefined) {
      document.documentElement.dataset.themeCustomPalette = previousThemePaletteBeforePreview;
      previousThemePaletteBeforePreview = undefined;
    }
  }

  function applyThemeColorLivePreview(preset: CustomThemePreset) {
    if (!themeColorDialogOpen.value) return;
    if (preset === "sand") {
      document.documentElement.dataset.themeBackground = "light";
      document.documentElement.dataset.themeCustomPalette = "";
      return;
    }
    document.documentElement.dataset.themeBackground = "custom";
    document.documentElement.dataset.themeCustomPalette = preset;
  }

  function selectThemeColorPreset(preset: CustomThemePreset) {
    suppressNextDraftPreview = false;
    themeColorPresetDraft.value = preset;
    applyThemeColorLivePreview(preset);
  }

  function openThemeColorDialog() {
    if (!themeColorDialogOpen.value) {
      previousThemeBackgroundBeforePreview = document.documentElement.dataset.themeBackground;
      previousThemePaletteBeforePreview = document.documentElement.dataset.themeCustomPalette;
    }
    if (themeColorPresetDraft.value !== props.customThemePreset) {
      suppressNextDraftPreview = true;
      themeColorPresetDraft.value = props.customThemePreset;
    }
    themeColorFilter.value = "all";
    themeColorSearch.value = "";
    loadRecentThemePresets();
    themeColorDialogOpen.value = true;
    void centerPresetDialog("theme-color");
  }

  function closeThemeColorDialog() {
    themeColorDialogOpen.value = false;
    restoreThemeColorPreviewIfNeeded();
    stopPresetDialogDraggingForKey("theme-color");
  }

  function handleThemeColorDialogConfirm() {
    previousThemeBackgroundBeforePreview = undefined;
    previousThemePaletteBeforePreview = undefined;
    props.onUpdateCustomThemePreset(themeColorPresetDraft.value);
    props.onUpdateThemeBackground("custom");
    pushRecentThemePreset(themeColorPresetDraft.value);
    closeThemeColorDialog();
  }

  watch(themeColorPresetDraft, (preset) => {
    if (suppressNextDraftPreview) {
      suppressNextDraftPreview = false;
      return;
    }
    applyThemeColorLivePreview(preset);
  });

  onBeforeUnmount(() => {
    restoreThemeColorPreviewIfNeeded();
  });

  function randomPickThemeColor() {
    const options = randomSelectableThemePresetOptions.value;
    if (options.length <= 0) {
      return;
    }
    const randomIndex = Math.floor(Math.random() * options.length);
    const picked = options[randomIndex];
    if (!picked) return;
    suppressNextDraftPreview = false;
    themeColorPresetDraft.value = picked.value;
  }

  function openThemeImageDialog() {
    themeImageSourceDraft.value = props.customThemeBackgroundSource || "local";
    themeImageLocalPathDraft.value = props.customThemeBackgroundLocalPath;
    themeImageRemoteUrlDraft.value = props.customThemeBackgroundRemoteUrl;
    themeImageFitDraft.value = props.customThemeBackgroundFit;
    themeImagePositionXDraft.value = props.customThemeBackgroundPositionX;
    themeImagePositionYDraft.value = props.customThemeBackgroundPositionY;
    themeImagePositionXPercentDraft.value = props.customThemeBackgroundPositionXPercent;
    themeImagePositionYPercentDraft.value = props.customThemeBackgroundPositionYPercent;
    themeImageDialogError.value = "";
    themeImageDialogOpen.value = true;
    void centerPresetDialog("theme-image");
  }

  function currentThemeImagePreviewUrl() {
    if (themeImageSourceDraft.value === "local") {
      const localPath = themeImageLocalPathDraft.value.trim();
      return localPath ? convertFileSrc(localPath.replace(/\\/g, "/")) : "";
    }
    const remoteUrl = themeImageRemoteUrlDraft.value.trim();
    return /^https?:\/\//i.test(remoteUrl) ? remoteUrl : "";
  }

  function handleThemeImagePreviewError() {
    if (currentThemeImagePreviewUrl()) {
      themeImageDialogError.value = "图片加载失败，请检查路径或链接是否有效";
    }
  }

  function handleThemeImagePreviewLoad() {
    if (themeImageDialogError.value === "图片加载失败，请检查路径或链接是否有效") {
      themeImageDialogError.value = "";
    }
  }

  function closeThemeImageDialog() {
    themeImageDialogOpen.value = false;
    themeImageDialogError.value = "";
    stopPresetDialogDraggingForKey("theme-image");
  }

  async function handleThemeImagePick() {
    themeImageDialogError.value = "";
    themeImagePickerLoading.value = true;
    try {
      const selected = await chooseThemeBackgroundImage();
      if (selected?.trim()) {
        themeImageSourceDraft.value = "local";
        themeImageLocalPathDraft.value = selected.trim();
      }
    } catch (error) {
      themeImageDialogError.value = `选择图片失败：${String(error)}`;
    } finally {
      themeImagePickerLoading.value = false;
    }
  }

  function handleThemeImageDialogConfirm() {
    const remoteUrl = themeImageRemoteUrlDraft.value.trim();
    if (
      themeImageSourceDraft.value === "remote"
      && remoteUrl
      && !/^https?:\/\//i.test(remoteUrl)
    ) {
      themeImageDialogError.value = "网络图片地址只支持 http 或 https 链接";
      return;
    }

    props.onUpdateCustomThemeBackgroundSource(themeImageSourceDraft.value);
    props.onUpdateCustomThemeBackgroundLocalPath(themeImageLocalPathDraft.value.trim());
    props.onUpdateCustomThemeBackgroundRemoteUrl(remoteUrl);
    props.onUpdateCustomThemeBackgroundFit(themeImageFitDraft.value);
    props.onUpdateCustomThemeBackgroundPositionX(themeImagePositionXDraft.value);
    props.onUpdateCustomThemeBackgroundPositionY(themeImagePositionYDraft.value);
    props.onUpdateCustomThemeBackgroundPositionXPercent(themeImagePositionXPercentDraft.value);
    props.onUpdateCustomThemeBackgroundPositionYPercent(themeImagePositionYPercentDraft.value);
    closeThemeImageDialog();
  }

  function handleThemeImageDialogClear() {
    themeImageLocalPathDraft.value = "";
    themeImageRemoteUrlDraft.value = "";
    props.onClearCustomThemeBackground();
    closeThemeImageDialog();
  }

  return {
    currentThemeBackgroundImageSummary,
    currentCustomThemePresetMeta,
    currentThemeColorDraftMeta,
    isAppliedThemeColor,
    isDraftThemeColor,
    handleThemeBackgroundChange,
    selectThemeColorPreset,
    openThemeColorDialog,
    closeThemeColorDialog,
    handleThemeColorDialogConfirm,
    randomPickThemeColor,
    openThemeImageDialog,
    currentThemeImagePreviewUrl,
    handleThemeImagePreviewError,
    handleThemeImagePreviewLoad,
    closeThemeImageDialog,
    handleThemeImagePick,
    handleThemeImageDialogConfirm,
    handleThemeImageDialogClear
  };
}
