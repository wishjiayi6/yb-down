import test from "node:test";
import assert from "node:assert/strict";
import { isMacOS } from "../../src/shared/platform";
import {
  buildHardwareAccelOptions,
  recommendHardwareAccelMode
} from "../../src/features/downloader/utils/hardwareAccel";

function withMockNavigator(
  mockValue: { platform?: string; userAgent?: string } | undefined,
  run: () => void
) {
  const originalDescriptor = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", {
    value: mockValue,
    configurable: true,
    writable: true
  });
  try {
    run();
  } finally {
    if (originalDescriptor) {
      Object.defineProperty(globalThis, "navigator", originalDescriptor);
    } else {
      delete (globalThis as Record<string, unknown>).navigator;
    }
  }
}

test("isMacOS detects macOS via platform or userAgent and rejects other platforms", () => {
  withMockNavigator({ platform: "MacIntel", userAgent: "Mozilla/5.0" }, () => {
    assert.equal(isMacOS(), true);
  });
  withMockNavigator({ platform: "", userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)" }, () => {
    assert.equal(isMacOS(), true);
  });
  withMockNavigator({ platform: "Win32", userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" }, () => {
    assert.equal(isMacOS(), false);
  });
  withMockNavigator({ platform: "Linux x86_64", userAgent: "Mozilla/5.0 (X11; Linux x86_64)" }, () => {
    assert.equal(isMacOS(), false);
  });
  withMockNavigator(undefined, () => {
    assert.equal(isMacOS(), false);
  });
});

test("buildHardwareAccelOptions includes videotoolbox, deduplicates, and filters unknown entries", () => {
  const options = buildHardwareAccelOptions([
    "auto",
    "videotoolbox",
    "CUDA",
    "videotoolbox",
    "vulkan",
    "disabled"
  ]);
  assert.deepEqual(options, [
    { value: "disabled", label: "关闭" },
    { value: "auto", label: "自动" },
    { value: "videotoolbox", label: "Apple VideoToolbox" },
    { value: "cuda", label: "NVIDIA CUDA" }
  ]);
});

test("recommendHardwareAccelMode prioritizes Apple VideoToolbox and GPU-specific decoders", () => {
  const macOptions = buildHardwareAccelOptions(["auto", "videotoolbox"]);
  assert.equal(
    recommendHardwareAccelMode([{ name: "Apple M2 Pro" }], macOptions).mode,
    "videotoolbox"
  );
  assert.equal(
    recommendHardwareAccelMode([{ name: "Intel UHD Graphics 630" }], macOptions).mode,
    "videotoolbox"
  );

  const winOptions = buildHardwareAccelOptions(["auto", "cuda", "qsv", "d3d11va", "dxva2"]);
  assert.equal(
    recommendHardwareAccelMode([{ name: "NVIDIA GeForce RTX 4080" }], winOptions).mode,
    "cuda"
  );
  assert.equal(
    recommendHardwareAccelMode([{ name: "Intel Iris Xe" }], winOptions).mode,
    "qsv"
  );
  assert.equal(
    recommendHardwareAccelMode([{ name: "AMD Radeon RX 7800 XT" }], winOptions).mode,
    "d3d11va"
  );

  assert.equal(
    recommendHardwareAccelMode([{ name: "Unknown GPU" }], [{ value: "disabled", label: "关闭" }]).mode,
    "disabled"
  );
});
