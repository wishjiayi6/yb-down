import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { parse, compileScript, compileTemplate } from "@vue/compiler-sfc";
import ts from "typescript";
import * as Vue from "vue";
import { renderToString } from "@vue/server-renderer";

function compileSfcComponent(relativePath: string): Vue.Component {
  const fullPath = path.resolve(process.cwd(), relativePath);
  const source = fs.readFileSync(fullPath, "utf8");
  const { descriptor, errors } = parse(source, { filename: fullPath });
  assert.equal(errors.length, 0, `SFC parse errors in ${relativePath}: ${errors.join(", ")}`);

  const script = compileScript(descriptor, {
    id: relativePath,
    inlineTemplate: false
  });
  const template = compileTemplate({
    source: descriptor.template?.content || "",
    filename: fullPath,
    id: relativePath,
    compilerOptions: {
      bindingMetadata: script.bindings
    }
  });
  assert.equal(
    template.errors.length,
    0,
    `Template compile errors in ${relativePath}: ${template.errors.join(", ")}`
  );

  const combinedTs = `${script.content}\n${template.code}\nmodule.exports.default.render = render;`;
  const transpiled = ts.transpileModule(combinedTs, {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2020,
      esModuleInterop: true
    }
  });

  const mod: { exports: { default?: Vue.Component } } = { exports: {} };
  const sandbox = {
    module: mod,
    exports: mod.exports,
    require(id: string) {
      if (id === "vue") return Vue;
      throw new Error(`Unexpected import in ${relativePath}: ${id}`);
    }
  };
  vm.runInNewContext(transpiled.outputText, sandbox, { filename: fullPath });
  assert.ok(mod.exports.default, `Component default export missing in ${relativePath}`);
  return mod.exports.default;
}

test("Vue SFC integration: YoutubeVerificationDialog renders dialog, actions, and loading state", async () => {
  const Comp = compileSfcComponent("src/features/app/components/YoutubeVerificationDialog.vue");
  const noop = () => {};

  const hiddenHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: false,
        dragging: false,
        dialogStyle: { left: "50%", top: "50%" },
        loginWindowOpening: false,
        onClose: noop,
        onStartDrag: noop,
        onOpenVerificationWindow: noop,
        onOpenAccountLogin: noop,
        onOpenCookieImport: noop
      })
    })
  );
  assert.ok(!hiddenHtml.includes("检测到 YouTube 人机验证"));

  const visibleHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: true,
        dragging: false,
        dialogStyle: { left: "50%", top: "50%" },
        loginWindowOpening: true,
        onClose: noop,
        onStartDrag: noop,
        onOpenVerificationWindow: noop,
        onOpenAccountLogin: noop,
        onOpenCookieImport: noop
      })
    })
  );
  assert.ok(visibleHtml.includes('role="dialog"'));
  assert.ok(visibleHtml.includes("检测到 YouTube 人机验证"));
  assert.ok(visibleHtml.includes("打开验证窗口"));
  assert.ok(visibleHtml.includes("打开中..."));
  assert.ok(visibleHtml.includes("cookie导入"));
});

test("Vue SFC integration: AutoShutdownDialog renders countdown seconds and action buttons", async () => {
  const Comp = compileSfcComponent("src/features/app/components/AutoShutdownDialog.vue");
  const noop = () => {};

  const hiddenHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: false,
        seconds: 15,
        onCancel: noop,
        onExecuteNow: noop
      })
    })
  );
  assert.ok(!hiddenHtml.includes("自动关机倒计时"));

  const visibleHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: true,
        seconds: 15,
        onCancel: noop,
        onExecuteNow: noop
      })
    })
  );
  assert.ok(visibleHtml.includes("自动关机倒计时"));
  assert.ok(visibleHtml.includes(">15<"));
  assert.ok(visibleHtml.includes("取消关机"));
  assert.ok(visibleHtml.includes("立即关机"));
});

test("Vue SFC integration: SpeedSwitchToast renders status toast when message is non-empty", async () => {
  const Comp = compileSfcComponent("src/features/app/components/SpeedSwitchToast.vue");

  const emptyHtml = await renderToString(
    Vue.createSSRApp({ render: () => Vue.h(Comp, { message: "" }) })
  );
  assert.ok(!emptyHtml.includes('role="status"'));

  const toastHtml = await renderToString(
    Vue.createSSRApp({ render: () => Vue.h(Comp, { message: "已切换下载限速：100Mbps" }) })
  );
  assert.ok(toastHtml.includes('role="status"'));
  assert.ok(toastHtml.includes("已切换下载限速：100Mbps"));
});

test("Vue SFC integration: TaskContextMenu renders section-specific actions", async () => {
  const Comp = compileSfcComponent("src/features/progress/components/TaskContextMenu.vue");
  const noop = () => {};

  const hiddenHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: false,
        x: 10,
        y: 20,
        section: "downloading",
        showPlayVideo: false,
        showPauseCurrentTask: true,
        showResumeCurrentTask: false,
        onCancel: noop,
        onCancelAll: noop,
        onPauseCurrentTask: noop,
        onResumeCurrentTask: noop,
        onDelete: noop,
        onDeleteAll: noop,
        onPlayVideo: noop,
        onOpenOutputDir: noop
      })
    })
  );
  assert.ok(!hiddenHtml.includes("task-context-menu"));

  const parsingHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: true,
        x: 10,
        y: 20,
        section: "parsing",
        showPlayVideo: false,
        showPauseCurrentTask: false,
        showResumeCurrentTask: false,
        onCancel: noop,
        onCancelAll: noop,
        onPauseCurrentTask: noop,
        onResumeCurrentTask: noop,
        onDelete: noop,
        onDeleteAll: noop,
        onPlayVideo: noop,
        onOpenOutputDir: noop
      })
    })
  );
  assert.ok(parsingHtml.includes("取消当前解析"));
  assert.ok(parsingHtml.includes("取消全部解析"));

  const downloadingHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        visible: true,
        x: 15,
        y: 25,
        section: "downloading",
        showPlayVideo: false,
        showPauseCurrentTask: true,
        showResumeCurrentTask: false,
        onCancel: noop,
        onCancelAll: noop,
        onPauseCurrentTask: noop,
        onResumeCurrentTask: noop,
        onDelete: noop,
        onDeleteAll: noop,
        onPlayVideo: noop,
        onOpenOutputDir: noop
      })
    })
  );
  assert.ok(downloadingHtml.includes("暂停当前任务"));
  assert.ok(downloadingHtml.includes("打开当前位置"));
  assert.ok(!downloadingHtml.includes("继续当前任务"));
});

test("Vue SFC integration: CollectionGroupIcon renders platform-specific SVG variants", async () => {
  const Comp = compileSfcComponent("src/features/download/components/CollectionGroupIcon.vue");
  for (const kind of ["home", "video", "collection", "favorite", "bangumi", "course", "yt-home"]) {
    const html = await renderToString(
      Vue.createSSRApp({ render: () => Vue.h(Comp, { kind }) })
    );
    assert.ok(html.includes(`is-${kind}`), `Expected class is-${kind}`);
    assert.ok(html.includes("<svg"), `Expected SVG icon for ${kind}`);
  }
});

test("Vue SFC integration: ProgressDeleteAndCleanupDialogs renders active dialog states", async () => {
  const fullPath = path.resolve(process.cwd(), "src/features/progress/components/ProgressDeleteAndCleanupDialogs.vue");
  const source = fs.readFileSync(fullPath, "utf8");
  const { descriptor, errors } = parse(source, { filename: fullPath });
  assert.equal(errors.length, 0);
  const script = compileScript(descriptor, { id: "ProgressDeleteAndCleanupDialogs.vue", inlineTemplate: false });
  const template = compileTemplate({
    source: descriptor.template?.content || "",
    filename: fullPath,
    id: "ProgressDeleteAndCleanupDialogs.vue",
    compilerOptions: { bindingMetadata: script.bindings }
  });
  assert.equal(template.errors.length, 0);
  const transpiled = ts.transpileModule(
    `${script.content}\n${template.code}\nmodule.exports.default.render = render;`,
    { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, esModuleInterop: true } }
  );
  const mod: { exports: { default?: Vue.Component } } = { exports: {} };
  vm.runInNewContext(
    transpiled.outputText,
    {
      module: mod,
      exports: mod.exports,
      require(id: string) {
        if (id === "vue") return Vue;
        if (id === "../context/progressPageContext") {
          return {
            useProgressPageContext: () => ({
              onOpenCompletedVideo: () => {},
              onOpenOutputDir: () => {}
            })
          };
        }
        throw new Error(`Unexpected import: ${id}`);
      }
    },
    { filename: fullPath }
  );
  const Comp = mod.exports.default!;

  const html = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        showDeleteAllDownloadingDialog: true,
        deleteDownloadingSubmitting: true,
        deleteDownloadingProgress: { deleted: 2, processed: 2, total: 4 },
        showClearCompletedDialog: false,
        clearCompletedSubmitting: false,
        clearCompletedProgress: null,
        showDeleteFilesDialog: false,
        deleteDialogTitleEmoji: "",
        deleteDialogTitle: "",
        deleteDialogDescription: "",
        deleteFilesSubmitting: false,
        deleteFilesProgress: null,
        deleteFilesFeedback: "",
        showHistoryCleanupDialog: false,
        historyCleanupTitleEmoji: "",
        historyCleanupDescription: "",
        historyCleanupFeedback: "",
        historyCleanupSubmitting: false,
        historyContextMenu: { visible: false, x: 0, y: 0, task: null }
      })
    })
  );
  assert.ok(html.includes("删除全部下载任务？"));
  assert.ok(html.includes("已删 2 / 共 4 个视频"));
  assert.ok(html.includes("width:50%"));
});

test("Vue SFC integration: EmptyState renders 3-element minimal empty state", async () => {
  const Comp = compileSfcComponent("src/shared/components/EmptyState.vue");

  const dlHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        tone: "blue",
        icon: "download",
        title: "暂无下载任务",
        description: "开始下载任务后，实时进度与网速将在此展示"
      })
    })
  );
  assert.ok(dlHtml.includes("minimal-empty-root"));
  assert.ok(dlHtml.includes("tone-blue"));
  assert.ok(dlHtml.includes("暂无下载任务"));
  assert.ok(!dlHtml.includes("minimal-empty-inline-link"));

  const filterHtml = await renderToString(
    Vue.createSSRApp({
      render: () => Vue.h(Comp, {
        tone: "blue",
        icon: "history",
        title: "未找到匹配的历史记录",
        description: "当前筛选条件下暂无记录，",
        inlineActionLabel: "重置筛选"
      })
    })
  );
  assert.ok(filterHtml.includes("未找到匹配的历史记录"));
  assert.ok(filterHtml.includes("重置筛选"));
});
