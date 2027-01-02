import { readAudioFileDataUrl } from "../shared/tauri/filesystem";
import type { CompletedPromptSoundPreset } from "../features/downloader/types";

export interface PlayCompletionSoundOptions {
  preset: CompletedPromptSoundPreset;
  /** 音量百分比，范围 0 ~ 100 */
  volume: number;
  /** 自定义音频本地文件路径（preset === "custom" 时使用） */
  customPath?: string;
  /** 为 true 时跳过 2.5 秒防轰炸冷却（如试听或切换预览） */
  force?: boolean;
}

/** 批量任务并发完成时的防轰炸冷却时间（毫秒） */
export const COMPLETION_SOUND_COOLDOWN_MS = 2500;

/** 自定义本地音频最长播放时长（毫秒），超出前自动平滑淡出停止 */
const CUSTOM_AUDIO_MAX_MS = 5000;
const CUSTOM_AUDIO_FADE_OUT_MS = 550;

let sharedAudioContext: AudioContext | null = null;
let lastPlayedAt = 0;

interface ActivePlaybackHandle {
  stop: () => void;
}

let activePlayback: ActivePlaybackHandle | null = null;
const customAudioDataUrlCache = new Map<string, string>();

function getAudioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  const AudioCtx = window.AudioContext
    || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!AudioCtx) return null;
  if (!sharedAudioContext || sharedAudioContext.state === "closed") {
    sharedAudioContext = new AudioCtx();
  }
  return sharedAudioContext;
}

function clampVolume(volumePercent: number): number {
  if (!Number.isFinite(volumePercent)) return 0.6;
  return Math.max(0, Math.min(1, volumePercent / 100));
}

/** 立即停止当前正在播放的提示音实例。 */
export function stopCompletionSound() {
  if (activePlayback) {
    try {
      activePlayback.stop();
    } catch {
      // 忽略停止时的异常
    }
    activePlayback = null;
  }
}

/** 调度一个带平滑 ADSR 包络的单音，避免启停爆音（click/pop）。 */
function scheduleSoftTone(
  ctx: AudioContext,
  destination: AudioNode,
  options: {
    type: OscillatorType;
    frequency: number;
    endFrequency?: number;
    startTime: number;
    attack: number;
    duration: number;
    peakGain: number;
  }
): OscillatorNode {
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = options.type;
  osc.frequency.setValueAtTime(options.frequency, options.startTime);
  if (options.endFrequency && options.endFrequency !== options.frequency) {
    osc.frequency.exponentialRampToValueAtTime(
      options.endFrequency,
      options.startTime + Math.max(0.02, options.duration * 0.72)
    );
  }

  const floorGain = 0.0001;
  gain.gain.setValueAtTime(floorGain, options.startTime);
  gain.gain.linearRampToValueAtTime(
    Math.max(floorGain, options.peakGain),
    options.startTime + Math.max(0.004, options.attack)
  );
  gain.gain.exponentialRampToValueAtTime(
    floorGain,
    options.startTime + Math.max(options.attack + 0.02, options.duration)
  );

  osc.connect(gain);
  gain.connect(destination);

  osc.start(options.startTime);
  osc.stop(options.startTime + options.duration + 0.03);
  return osc;
}

async function playSynthesizedPreset(
  preset: Exclude<CompletedPromptSoundPreset, "custom" | "none">,
  gainScale: number
) {
  const ctx = getAudioContext();
  if (!ctx) return;
  if (ctx.state === "suspended") {
    await ctx.resume();
  }

  const now = ctx.currentTime + 0.012;
  const master = ctx.createGain();
  master.gain.setValueAtTime(Math.max(0.0001, gainScale), now);
  master.connect(ctx.destination);

  const oscillators: OscillatorNode[] = [];
  let totalSeconds = 0.7;

  if (preset === "chime") {
    // 清脆风铃：C6 (1046.5Hz) -> G6 (1567.98Hz) + 柔和泛音，总长约 0.65s
    oscillators.push(
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 1046.5,
        startTime: now,
        attack: 0.012,
        duration: 0.34,
        peakGain: 0.36
      }),
      scheduleSoftTone(ctx, master, {
        type: "triangle",
        frequency: 2093.0,
        startTime: now,
        attack: 0.01,
        duration: 0.22,
        peakGain: 0.09
      }),
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 1567.98,
        startTime: now + 0.13,
        attack: 0.012,
        duration: 0.52,
        peakGain: 0.4
      }),
      scheduleSoftTone(ctx, master, {
        type: "triangle",
        frequency: 3135.96,
        startTime: now + 0.13,
        attack: 0.01,
        duration: 0.32,
        peakGain: 0.08
      })
    );
    totalSeconds = 0.68;
  } else if (preset === "marimba") {
    // 温润木琴：G5 (783.99Hz) -> C6 (1046.5Hz)，木质短促温暖，总长约 0.45s
    oscillators.push(
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 783.99,
        startTime: now,
        attack: 0.006,
        duration: 0.2,
        peakGain: 0.44
      }),
      scheduleSoftTone(ctx, master, {
        type: "triangle",
        frequency: 783.99 * 4,
        startTime: now,
        attack: 0.004,
        duration: 0.055,
        peakGain: 0.07
      }),
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 1046.5,
        startTime: now + 0.12,
        attack: 0.006,
        duration: 0.32,
        peakGain: 0.48
      }),
      scheduleSoftTone(ctx, master, {
        type: "triangle",
        frequency: 1046.5 * 4,
        startTime: now + 0.12,
        attack: 0.004,
        duration: 0.065,
        peakGain: 0.07
      })
    );
    totalSeconds = 0.47;
  } else if (preset === "bubble") {
    // 轻盈水滴：520Hz -> 1100Hz 指数滑音，俏皮灵动，总长约 0.25s
    oscillators.push(
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 520,
        endFrequency: 1100,
        startTime: now,
        attack: 0.01,
        duration: 0.23,
        peakGain: 0.42
      }),
      scheduleSoftTone(ctx, master, {
        type: "sine",
        frequency: 1040,
        endFrequency: 1650,
        startTime: now + 0.03,
        attack: 0.008,
        duration: 0.16,
        peakGain: 0.12
      })
    );
    totalSeconds = 0.28;
  } else if (preset === "crystal") {
    // 极简光音：C5 -> E5 -> G5 柔和三音琶音（间隔 70ms），总长约 0.85s
    const notes = [523.25, 659.25, 783.99];
    notes.forEach((freq, idx) => {
      const onset = now + idx * 0.07;
      const dur = idx === notes.length - 1 ? 0.68 : 0.42;
      oscillators.push(
        scheduleSoftTone(ctx, master, {
          type: "sine",
          frequency: freq,
          startTime: onset,
          attack: 0.014,
          duration: dur,
          peakGain: 0.34
        }),
        scheduleSoftTone(ctx, master, {
          type: "triangle",
          frequency: freq * 2,
          startTime: onset,
          attack: 0.012,
          duration: dur * 0.62,
          peakGain: 0.08
        })
      );
    });
    totalSeconds = 0.88;
  }

  let cleanupTimer: number | null = null;
  const handle: ActivePlaybackHandle = {
    stop() {
      if (cleanupTimer !== null) {
        window.clearTimeout(cleanupTimer);
        cleanupTimer = null;
      }
      const stopTime = ctx.currentTime;
      try {
        master.gain.cancelScheduledValues(stopTime);
        master.gain.setTargetAtTime(0.0001, stopTime, 0.012);
      } catch {
        // 忽略音频上下文关闭异常
      }
      oscillators.forEach((osc) => {
        try {
          osc.stop(stopTime + 0.04);
        } catch {
          // 忽略已停止的振荡器
        }
      });
    }
  };

  activePlayback = handle;
  cleanupTimer = window.setTimeout(() => {
    if (activePlayback === handle) {
      activePlayback = null;
    }
    try {
      master.disconnect();
    } catch {
      // 忽略断开异常
    }
  }, Math.ceil((totalSeconds + 0.1) * 1000));
}

async function resolveCustomAudioDataUrl(path: string): Promise<string> {
  const cached = customAudioDataUrlCache.get(path);
  if (cached) return cached;
  const dataUrl = await readAudioFileDataUrl(path);
  if (customAudioDataUrlCache.size > 6) {
    const oldestKey = customAudioDataUrlCache.keys().next().value;
    if (oldestKey) {
      customAudioDataUrlCache.delete(oldestKey);
    }
  }
  customAudioDataUrlCache.set(path, dataUrl);
  return dataUrl;
}

async function playCustomAudioFile(path: string, gainScale: number) {
  const dataUrl = await resolveCustomAudioDataUrl(path);
  const audio = new Audio(dataUrl);
  audio.volume = gainScale;
  audio.currentTime = 0;

  let fadeInterval: number | null = null;
  let fadeStartTimer: number | null = null;
  let hardStopTimer: number | null = null;

  const cleanupTimers = () => {
    if (fadeStartTimer !== null) {
      window.clearTimeout(fadeStartTimer);
      fadeStartTimer = null;
    }
    if (hardStopTimer !== null) {
      window.clearTimeout(hardStopTimer);
      hardStopTimer = null;
    }
    if (fadeInterval !== null) {
      window.clearInterval(fadeInterval);
      fadeInterval = null;
    }
  };

  const handle: ActivePlaybackHandle = {
    stop() {
      cleanupTimers();
      try {
        audio.pause();
        audio.currentTime = 0;
      } catch {
        // 忽略停止异常
      }
    }
  };

  activePlayback = handle;

  audio.addEventListener("ended", () => {
    cleanupTimers();
    if (activePlayback === handle) {
      activePlayback = null;
    }
  });

  // 最长 5 秒自动平滑淡出停止，防止用户误选长音乐失控
  fadeStartTimer = window.setTimeout(() => {
    const startVol = audio.volume;
    const steps = 11;
    const stepMs = Math.floor(CUSTOM_AUDIO_FADE_OUT_MS / steps);
    let step = 0;
    fadeInterval = window.setInterval(() => {
      step += 1;
      const ratio = Math.max(0, 1 - step / steps);
      audio.volume = Math.max(0, startVol * ratio);
      if (step >= steps) {
        handle.stop();
        if (activePlayback === handle) {
          activePlayback = null;
        }
      }
    }, stepMs);
  }, CUSTOM_AUDIO_MAX_MS - CUSTOM_AUDIO_FADE_OUT_MS);

  hardStopTimer = window.setTimeout(() => {
    handle.stop();
    if (activePlayback === handle) {
      activePlayback = null;
    }
  }, CUSTOM_AUDIO_MAX_MS + 100);

  try {
    await audio.play();
  } catch (error) {
    handle.stop();
    if (activePlayback === handle) {
      activePlayback = null;
    }
    throw error;
  }
}

/**
 * 统一调度播放下载完成提示音：
 * - 非强制播放默认启用 2.5 秒防轰炸冷却节流；
 * - 每次播放前先停止上一个正在播放的音频实例；
 * - 若自定义音频不可用，自动回退到默认清脆风铃（chime）。
 */
export async function playCompletionSound(options: PlayCompletionSoundOptions): Promise<boolean> {
  if (options.preset === "none") {
    return false;
  }

  const gainScale = clampVolume(options.volume);
  if (gainScale <= 0) {
    return false;
  }

  const now = Date.now();
  if (!options.force && now - lastPlayedAt < COMPLETION_SOUND_COOLDOWN_MS) {
    return false;
  }
  if (!options.force) {
    lastPlayedAt = now;
  }

  stopCompletionSound();

  if (options.preset === "custom") {
    const trimmedPath = (options.customPath || "").trim();
    if (trimmedPath) {
      try {
        await playCustomAudioFile(trimmedPath, gainScale);
        return true;
      } catch (error) {
        console.warn("自定义提示音播放失败，已回退到内置风铃音效", error);
      }
    }
    await playSynthesizedPreset("chime", gainScale);
    return true;
  }

  await playSynthesizedPreset(options.preset, gainScale);
  return true;
}

/** 清空自定义音频缓存（例如测试或更换路径时）。 */
export function clearCustomSoundCache() {
  customAudioDataUrlCache.clear();
}
