import type { GpuInfo, HardwareAccelMode, HardwareAccelOption } from "../types";

const HARDWARE_ACCEL_LABELS: Record<Exclude<HardwareAccelMode, "disabled">, string> = {
  auto: "自动",
  videotoolbox: "Apple VideoToolbox",
  cuda: "NVIDIA CUDA",
  qsv: "Intel QSV",
  d3d11va: "D3D11VA",
  dxva2: "DXVA2"
};

/** 将后端返回的硬件加速名称转换为界面可用选项（去重并始终包含“关闭”）。 */
export function buildHardwareAccelOptions(values: string[]): HardwareAccelOption[] {
  const options: HardwareAccelOption[] = [{ value: "disabled", label: "关闭" }];
  const seen = new Set<string>(["disabled"]);

  for (const rawValue of values) {
    const value = rawValue.trim().toLowerCase();
    if (value in HARDWARE_ACCEL_LABELS && !seen.has(value)) {
      seen.add(value);
      const mode = value as Exclude<HardwareAccelMode, "disabled">;
      options.push({
        value: mode,
        label: HARDWARE_ACCEL_LABELS[mode]
      });
    }
  }

  return options;
}

/** 根据显卡信息与当前 ffmpeg 能力推荐硬件加速模式。 */
export function recommendHardwareAccelMode(
  gpuInfos: GpuInfo[],
  options: HardwareAccelOption[]
): { mode: HardwareAccelMode; hint: string } {
  const hasOption = (value: HardwareAccelMode) => options.some((item) => item.value === value);
  const normalized = gpuInfos
    .map((item) => `${item.name} ${item.videoProcessor || ""}`.toLowerCase())
    .join(" ");

  if (normalized.includes("apple") && hasOption("videotoolbox")) {
    return { mode: "videotoolbox", hint: "已按 Apple GPU 推荐 VideoToolbox。" };
  }

  if (normalized.includes("nvidia") || normalized.includes("geforce") || normalized.includes("rtx")) {
    if (hasOption("cuda")) {
      return { mode: "cuda", hint: "已按 NVIDIA 显卡推荐 CUDA。" };
    }
    if (hasOption("d3d11va")) {
      return { mode: "d3d11va", hint: "检测到 NVIDIA 显卡，回退推荐 D3D11VA。" };
    }
    if (hasOption("videotoolbox")) {
      return { mode: "videotoolbox", hint: "已按当前 ffmpeg 能力推荐 Apple VideoToolbox。" };
    }
  }

  if (normalized.includes("intel")) {
    if (hasOption("qsv")) {
      return { mode: "qsv", hint: "已按 Intel 显卡推荐 QSV。" };
    }
    if (hasOption("d3d11va")) {
      return { mode: "d3d11va", hint: "检测到 Intel 显卡，回退推荐 D3D11VA。" };
    }
    if (hasOption("videotoolbox")) {
      return { mode: "videotoolbox", hint: "已按当前 ffmpeg 能力推荐 Apple VideoToolbox。" };
    }
  }

  if (normalized.includes("amd") || normalized.includes("radeon")) {
    if (hasOption("d3d11va")) {
      return { mode: "d3d11va", hint: "已按 AMD 显卡推荐 D3D11VA。" };
    }
    if (hasOption("dxva2")) {
      return { mode: "dxva2", hint: "检测到 AMD 显卡，回退推荐 DXVA2。" };
    }
    if (hasOption("videotoolbox")) {
      return { mode: "videotoolbox", hint: "已按当前 ffmpeg 能力推荐 Apple VideoToolbox。" };
    }
  }

  if (hasOption("videotoolbox")) {
    return { mode: "videotoolbox", hint: "已按当前 ffmpeg 能力推荐 Apple VideoToolbox。" };
  }
  if (hasOption("auto")) {
    return { mode: "auto", hint: "已按当前 ffmpeg 能力推荐自动模式。" };
  }
  if (hasOption("d3d11va")) {
    return { mode: "d3d11va", hint: "已按当前 ffmpeg 能力推荐 D3D11VA。" };
  }
  if (hasOption("dxva2")) {
    return { mode: "dxva2", hint: "已按当前 ffmpeg 能力推荐 DXVA2。" };
  }

  return { mode: "disabled", hint: "当前未检测到可用的硬件加速推荐项。" };
}
