/**
 * 下载对话框独立窗口入口文件。
 * 创建 Vue 应用实例并挂载下载对话框组件，加载全局样式。
 */
import { createApp } from "vue";
import DownloadDialogWindowApp from "./DownloadDialogWindowApp.vue";
import "./styles.css";

const EDITABLE_CONTEXT_MENU_SELECTOR =
  'input:not([type="checkbox"]):not([type="radio"]):not([type="button"]):not([type="submit"]):not([type="reset"]):not([type="range"]):not([type="color"]), textarea, [contenteditable="true"], [contenteditable=""]';

window.addEventListener("contextmenu", (event) => {
  if (event.defaultPrevented) {
    return;
  }
  if (!(event.target instanceof Element && event.target.closest(EDITABLE_CONTEXT_MENU_SELECTOR))) {
    event.preventDefault();
  }
});

createApp(DownloadDialogWindowApp).mount("#app");
