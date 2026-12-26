/**
 * 主窗口入口文件。
 * 创建 Vue 应用实例并挂载到 DOM，加载全局样式。
 */
import { createApp } from "vue";
import App from "./App.vue";
import "./styles.css";

createApp(App).mount("#app");
