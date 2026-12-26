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
