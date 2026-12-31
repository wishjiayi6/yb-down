<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import bilibiliLogo from "../../../assets/bilibili-logo.svg";
import youtubeLogo from "../../../assets/youtube-logo.svg";
import {
  use as registerECharts,
  init as initECharts,
  graphic,
  type ECharts,
  type EChartsCoreOption,
} from "echarts/core";
import { BarChart, LineChart, PieChart } from "echarts/charts";
import { GridComponent, TooltipComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import {
  getDownloadStats,
  resetDownloadStats,
  setDownloadStatsRecordingEnabled,
  type DownloadStatsBreakdownItem,
  type DownloadStatsPlatform,
  type DownloadStatsRange,
  type DownloadStatsResponse,
} from "../../../shared/tauri/stats";

registerECharts([
  BarChart,
  LineChart,
  PieChart,
  GridComponent,
  TooltipComponent,
  CanvasRenderer,
]);

const props = defineProps<{
  pageMode?: boolean;
  onClose?: () => void;
}>();

const RANGE_OPTIONS: { value: DownloadStatsRange; label: string }[] = [
  { value: "today", label: "今日" },
  { value: "7d", label: "近7天" },
  { value: "30d", label: "近30天" },
  { value: "all", label: "全部" },
];

const PLATFORM_FILTER_OPTIONS: { value: DownloadStatsPlatform | null; label: string }[] = [
  { value: null, label: "全部" },
  { value: "bilibili", label: "B站" },
  { value: "youtube", label: "YouTube" },
];

type TrendViewMode = "total" | "stacked";

const activeRange = ref<DownloadStatsRange>("today");
const activePlatformFilter = ref<DownloadStatsPlatform | null>(null);
const trendViewMode = ref<TrendViewMode>("total");
const loading = ref(false);
const errorMessage = ref("");
const stats = ref<DownloadStatsResponse | null>(null);
const updatingRecording = ref(false);
const resetConfirmArmed = ref(false);
const resetting = ref(false);
let resetConfirmTimer: number | null = null;

const hoveredPlatformKey = ref<string | null>(null);

const trendChartEl = ref<HTMLElement | null>(null);
const platformChartEl = ref<HTMLElement | null>(null);
const resolutionChartEl = ref<HTMLElement | null>(null);
const dialogShellEl = ref<HTMLElement | null>(null);

let trendChart: ECharts | null = null;
let platformChart: ECharts | null = null;
let resolutionChart: ECharts | null = null;
let resizeObserver: ResizeObserver | null = null;
let resizeRafId: number | null = null;
let themeObserver: MutationObserver | null = null;
let loadSeq = 0;

// Unified design tokens (matching CSS custom properties)
const COLOR_BRAND_BLUE = "#2563EB";
const COLOR_BRAND_BLUE_SOFT = "#60A5FA";
const COLOR_ACCENT_AMBER = "#F59E0B";
const COLOR_PLATFORM_BILI = "#00AEEC";
const COLOR_PLATFORM_YT = "#EF4444";
const COLOR_PLATFORM_OTHER = "#8B5CF6";
const COLOR_AUDIO_MINT = "#10B981";
const COLOR_NEUTRAL_MUTED = "#CBD5E1";

const PLATFORM_COLORS: Record<string, string> = {
  bilibili: COLOR_PLATFORM_BILI,
  youtube: COLOR_PLATFORM_YT,
  other: COLOR_PLATFORM_OTHER,
};

const CONTENT_TYPE_COLORS: Record<string, string> = {
  bili_single: COLOR_PLATFORM_BILI,
  bili_collection: COLOR_BRAND_BLUE,
  bili_bangumi: "#FB7299",
  bili_cheese: COLOR_ACCENT_AMBER,
  yt_video: COLOR_PLATFORM_YT,
  yt_playlist: COLOR_BRAND_BLUE,
  yt_shorts: COLOR_ACCENT_AMBER,
  yt_live: COLOR_AUDIO_MINT,
  legacy: COLOR_NEUTRAL_MUTED,
  other: COLOR_NEUTRAL_MUTED,
};

function formatTraffic(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  const digits = value >= 100 || index === 0 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[index]}`;
}

function formatDurationHuman(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds <= 0) return "0 分钟";
  const seconds = Math.floor(totalSeconds);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remainSeconds = seconds % 60;
  if (hours > 0) {
    return minutes > 0 ? `${hours} 小时 ${minutes} 分` : `${hours} 小时`;
  }
  if (minutes > 0) {
    return `${minutes} 分 ${remainSeconds} 秒`;
  }
  return `${remainSeconds} 秒`;
}

function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "--";
  return `${formatTraffic(bytesPerSec)}/s`;
}

// Unified 14px linear SVG icons for ECharts HTML tooltips
const SVG_ICON_CLOCK =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto;vertical-align:-2px"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>';
const SVG_ICON_CALENDAR =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto;vertical-align:-2px"><rect x="3" y="4" width="18" height="18" rx="2"/><path d="M16 2v4M8 2v4M3 10h18"/></svg>';
const SVG_ICON_VIDEO =
  '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto"><rect x="2" y="5" width="15" height="14" rx="2"/><path d="m17 10 5-3v10l-5-3"/></svg>';
const SVG_ICON_TRAFFIC =
  '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto"><path d="M12 3v14M7 12l5 5 5-5M4 20h16"/></svg>';
const SVG_ICON_SPARK =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 9h4M7 13h2M14 9l3 3-3 3"/></svg>';
const SVG_ICON_AUDIO =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="flex:0 0 auto"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>';

function platformIconHtml(key: string): string {
  if (key === "bilibili") {
    return `<img src="${bilibiliLogo}" alt="B站" style="width:14px;height:14px;object-fit:contain;vertical-align:-2px;flex:0 0 auto;display:inline-block" />`;
  }
  if (key === "youtube") {
    return `<img src="${youtubeLogo}" alt="YouTube" style="width:14px;height:14px;object-fit:contain;vertical-align:-2px;flex:0 0 auto;display:inline-block" />`;
  }
  return `<span style="width:9px;height:9px;border-radius:999px;background:${COLOR_PLATFORM_OTHER};display:inline-block;flex:0 0 auto"></span>`;
}

function platformLabelText(key: DownloadStatsPlatform | string): string {
  if (key === "bilibili") return "B站";
  if (key === "youtube") return "YouTube";
  return "其他";
}

const activePlatformFilterLogo = computed(() => {
  if (activePlatformFilter.value === "bilibili") return bilibiliLogo;
  if (activePlatformFilter.value === "youtube") return youtubeLogo;
  return "";
});

function readThemePalette() {
  const styles = window.getComputedStyle(document.documentElement);
  const pick = (name: string, fallback: string) => styles.getPropertyValue(name).trim() || fallback;
  const colorScheme = (styles.colorScheme || "").trim().toLowerCase();
  const isLight =
    colorScheme.startsWith("light")
    || document.documentElement.getAttribute("data-theme-background") === "light";
  const pieBorderColor = pick("--task-card-bg", isLight ? "#ffffff" : "#0b1321");
  return {
    isLight,
    text: pick("--app-text", isLight ? "#324255" : "#dbe7fb"),
    heading: pick("--heading-text", isLight ? "#182433" : "#f5fbff"),
    muted: pick("--muted-text", isLight ? "#64748b" : "#87a0c4"),
    border: pick("--panel-border", isLight ? "rgba(15, 23, 42, 0.12)" : "rgba(126, 165, 219, 0.18)"),
    pieBorderColor: pieBorderColor.startsWith("linear-gradient")
      ? (isLight ? "#ffffff" : "#0b1321")
      : pieBorderColor,
    tooltipExtraCssText:
      "background: var(--panel-bg); border: 1px solid var(--panel-border); color: var(--app-text); box-shadow: var(--shadow-soft); border-radius: 10px; padding: 10px 12px; font-variant-numeric: tabular-nums;",
    splitLine: pick(
      "--panel-border-soft",
      isLight ? "rgba(15, 23, 42, 0.08)" : "rgba(126, 165, 219, 0.12)",
    ),
  };
}

const hasAnyFinishedData = computed(() => (stats.value?.summary.finishedCount ?? 0) > 0);
const attemptedCount = computed(
  () => (stats.value?.summary.finishedCount ?? 0) + (stats.value?.summary.failedCount ?? 0),
);
const biliSummary = computed(() => stats.value?.platformSummaries.bilibili);
const ytSummary = computed(() => stats.value?.platformSummaries.youtube);

// Card 1 bottom Bilibili vs YouTube ratio bar
const kpiRatioSegments = computed(() => {
  const bili = biliSummary.value?.finishedCount ?? 0;
  const yt = ytSummary.value?.finishedCount ?? 0;
  const total = bili + yt;
  if (total <= 0) return { biliPct: 0, ytPct: 0, hasData: false };
  return {
    biliPct: Number(((bili / total) * 100).toFixed(1)),
    ytPct: Number(((yt / total) * 100).toFixed(1)),
    hasData: true,
  };
});

// Card 3 efficiency speed multiplier (video duration / download elapsed)
const efficiencyMultiplierText = computed(() => {
  const duration = stats.value?.summary.totalDurationSeconds ?? 0;
  const elapsed = stats.value?.summary.totalElapsedSeconds ?? 0;
  if (duration <= 0 || elapsed <= 0) return "";
  const ratio = duration / elapsed;
  if (ratio < 1) return "";
  const formatted = ratio >= 100 ? Math.round(ratio).toString() : ratio.toFixed(1).replace(/\.0$/, "");
  return `${formatted}x 实时`;
});

// Previous period delta comparison helper
interface DeltaBadge {
  text: string;
  direction: "up" | "down" | "flat";
  title: string;
}

function buildDeltaBadge(current: number, previous: number | undefined, range: DownloadStatsRange): DeltaBadge | null {
  if (range === "all" || previous === undefined || previous <= 0) return null;
  const diff = ((current - previous) / previous) * 100;
  const rounded = Math.round(diff);
  const periodHint = range === "today" ? "较昨日" : range === "7d" ? "较上7天" : "较上30天";
  if (rounded === 0) {
    return { text: "0%", direction: "flat", title: `${periodHint}持平` };
  }
  if (rounded > 0) {
    return { text: `↑ ${Math.min(rounded, 999)}%`, direction: "up", title: `${periodHint}增长 ${rounded}%` };
  }
  return { text: `↓ ${Math.abs(rounded)}%`, direction: "down", title: `${periodHint}下降 ${Math.abs(rounded)}%` };
}

const videosDelta = computed(() =>
  buildDeltaBadge(
    stats.value?.summary.finishedCount ?? 0,
    stats.value?.previousSummary?.finishedCount,
    activeRange.value,
  ),
);

const trafficDelta = computed(() =>
  buildDeltaBadge(
    stats.value?.summary.totalTrafficBytes ?? 0,
    stats.value?.previousSummary?.totalTrafficBytes,
    activeRange.value,
  ),
);

// Trend chart traffic unit (shared between chart and custom header legend)
const trendTrafficUnit = computed(() => {
  const maxTraffic = (stats.value?.trend ?? []).reduce(
    (acc, item) => Math.max(acc, item.trafficBytes ?? 0),
    0,
  );
  return maxTraffic >= 1024 * 1024 * 1024 ? "GB" : "MB";
});

// Bottom-left adaptive donut: "platform" when viewing all, "contentType" when drilled into a platform
const isContentTypeMode = computed(() => activePlatformFilter.value !== null);

const donutRawItems = computed(() =>
  isContentTypeMode.value ? (stats.value?.contentTypes ?? []) : (stats.value?.platforms ?? []),
);

const totalDonutCount = computed(() =>
  donutRawItems.value.reduce((sum, item) => sum + item.count, 0),
);

const donutLegendItems = computed(() => {
  const total = totalDonutCount.value;
  const colorTable = isContentTypeMode.value ? CONTENT_TYPE_COLORS : PLATFORM_COLORS;
  return donutRawItems.value.map((item) => ({
    ...item,
    color: colorTable[item.key] ?? COLOR_NEUTRAL_MUTED,
    percent: total > 0 ? Number(((item.count / total) * 100).toFixed(1)) : 0,
  }));
});

const hasOtherPlatform = computed(() =>
  (stats.value?.platforms ?? []).some((item) => item.key === "other" && item.count > 0),
);

const donutCardTitle = computed(() => {
  if (activePlatformFilter.value === "bilibili") return "B站内容类型";
  if (activePlatformFilter.value === "youtube") return "YouTube 内容类型";
  if (activePlatformFilter.value === "other") return "其他平台内容类型";
  return "平台分布";
});

const donutCenterSummary = computed(() => {
  const focusKey = hoveredPlatformKey.value;
  if (focusKey) {
    const matched = donutLegendItems.value.find((item) => item.key === focusKey);
    if (matched) {
      return {
        value: String(matched.count),
        label: `${matched.label} · ${matched.percent}%`,
        color: matched.color,
      };
    }
  }
  return {
    value: String(totalDonutCount.value),
    label: "总下载数",
    color: "",
  };
});

function selectPlatformFilter(platform: DownloadStatsPlatform | null) {
  if (activePlatformFilter.value === platform) return;
  hoveredPlatformKey.value = null;
  activePlatformFilter.value = platform;
  void loadStats(activeRange.value, platform);
}

function togglePlatformFilter(key: string) {
  if (key !== "bilibili" && key !== "youtube" && key !== "other") return;
  hoveredPlatformKey.value = null;
  activePlatformFilter.value = activePlatformFilter.value === key ? null : key;
  void loadStats(activeRange.value, activePlatformFilter.value);
}

function clearPlatformFilter() {
  selectPlatformFilter(null);
}

function setTrendViewMode(mode: TrendViewMode) {
  if (trendViewMode.value === mode) return;
  trendViewMode.value = mode;
  renderTrendChart();
}

function highlightDonutSlice(key: string | null) {
  hoveredPlatformKey.value = key;
  if (!platformChart) return;
  platformChart.dispatchAction({ type: "downplay", seriesIndex: 0 });
  if (key) {
    const idx = donutLegendItems.value.findIndex((item) => item.key === key);
    if (idx >= 0) {
      platformChart.dispatchAction({ type: "highlight", seriesIndex: 0, dataIndex: idx });
    }
  }
}

function disposeCharts() {
  trendChart?.dispose();
  platformChart?.dispose();
  resolutionChart?.dispose();
  trendChart = null;
  platformChart = null;
  resolutionChart = null;
}

function scheduleResizeCharts() {
  if (resizeRafId !== null) return;
  resizeRafId = window.requestAnimationFrame(() => {
    resizeRafId = null;
    trendChart?.resize();
    platformChart?.resize();
    resolutionChart?.resize();
  });
}

function renderTrendChart() {
  const data = stats.value;
  if (!data || !trendChartEl.value) return;
  const palette = readThemePalette();
  if (!trendChart) {
    trendChart = initECharts(trendChartEl.value);
  }

  const useGb = trendTrafficUnit.value === "GB";
  const divisor = useGb ? 1024 * 1024 * 1024 : 1024 * 1024;
  const trafficUnit = trendTrafficUnit.value;

  const isStacked = trendViewMode.value === "stacked" && !activePlatformFilter.value;

  const barSeries: EChartsCoreOption[] = isStacked
    ? [
        {
          name: "B站",
          type: "bar",
          stack: "videos",
          barMaxWidth: 18,
          itemStyle: {
            color: COLOR_PLATFORM_BILI,
            borderRadius: [0, 0, 0, 0],
          },
          data: data.trend.map((p) => p.bilibiliCount),
        },
        {
          name: "YouTube",
          type: "bar",
          stack: "videos",
          barMaxWidth: 18,
          itemStyle: {
            color: COLOR_PLATFORM_YT,
            borderRadius: [4, 4, 0, 0],
          },
          data: data.trend.map((p) => p.youtubeCount),
        },
      ]
    : [
        {
          name: "视频数",
          type: "bar",
          barMaxWidth: 18,
          itemStyle: {
            color: new graphic.LinearGradient(0, 0, 0, 1, [
              { offset: 0, color: COLOR_BRAND_BLUE },
              { offset: 1, color: "rgba(37, 99, 235, 0.52)" },
            ]),
            borderRadius: [5, 5, 0, 0],
          },
          data: data.trend.map((p) => p.videoCount),
        },
      ];

  const trendOption: EChartsCoreOption = {
    animationDuration: 340,
    tooltip: {
      trigger: "axis",
      confine: true,
      backgroundColor: "transparent",
      borderWidth: 0,
      padding: 0,
      extraCssText: palette.tooltipExtraCssText,
      textStyle: { color: palette.text, fontSize: 12 },
      axisPointer: {
        type: "shadow",
        shadowStyle: {
          color: palette.isLight ? "rgba(37, 99, 235, 0.06)" : "rgba(96, 165, 250, 0.08)",
        },
      },
      formatter: (params: unknown) => {
        const list = Array.isArray(params) ? params : [];
        const idx = list[0]?.dataIndex ?? 0;
        const point = data.trend[idx];
        if (!point || point.videoCount === null) return "";
        const titleIcon = data.range === "today" ? SVG_ICON_CLOCK : SVG_ICON_CALENDAR;
        const titleText = data.range === "today" ? `今日 ${point.label}` : point.key;
        const biliCount = point.bilibiliCount ?? 0;
        const ytCount = point.youtubeCount ?? 0;
        const platformDetail =
          !activePlatformFilter.value && (biliCount > 0 || ytCount > 0)
            ? `<div style="margin-top:6px;padding-top:6px;border-top:1px solid var(--panel-border-soft);font-size:11.5px;color:var(--muted-text);display:flex;align-items:center;gap:12px;flex-wrap:wrap"><span style="display:inline-flex;align-items:center;gap:4px">${platformIconHtml("bilibili")}B站 <strong style="color:var(--heading-text)">${biliCount}</strong></span><span style="display:inline-flex;align-items:center;gap:4px">${platformIconHtml("youtube")}YouTube <strong style="color:var(--heading-text)">${ytCount}</strong></span></div>`
            : "";
        return `
          <div style="min-width:158px;color:var(--app-text)">
            <div style="font-weight:700;margin-bottom:6px;color:var(--heading-text);display:flex;align-items:center;gap:6px">${titleIcon}<span>${titleText}</span></div>
            <div style="display:flex;justify-content:space-between;align-items:center;gap:14px">
              <span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_VIDEO}下载视频</span>
              <strong style="color:var(--heading-text)">${point.videoCount} 个</strong>
            </div>
            <div style="display:flex;justify-content:space-between;align-items:center;gap:14px;margin-top:3px">
              <span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_TRAFFIC}消耗流量</span>
              <strong style="color:var(--heading-text)">${formatTraffic(point.trafficBytes ?? 0)}</strong>
            </div>
            ${platformDetail}
          </div>
        `;
      },
    },
    grid: {
      left: 44,
      right: 52,
      top: 30,
      bottom: 24,
    },
    xAxis: {
      type: "category",
      data: data.trend.map((p) => p.label),
      axisLine: { lineStyle: { color: palette.border } },
      axisTick: { show: false },
      axisLabel: { color: palette.muted, fontSize: 11 },
    },
    yAxis: [
      {
        type: "value",
        name: "个",
        nameGap: 10,
        minInterval: 1,
        nameTextStyle: { color: palette.muted, fontSize: 11, align: "right" },
        axisLabel: { color: palette.muted, fontSize: 11 },
        splitLine: { lineStyle: { color: palette.splitLine } },
      },
      {
        type: "value",
        name: trafficUnit,
        nameGap: 10,
        nameTextStyle: { color: palette.muted, fontSize: 11, align: "left" },
        axisLabel: { color: palette.muted, fontSize: 11 },
        splitLine: { show: false },
      },
    ],
    series: [
      ...barSeries,
      {
        name: `流量 (${trafficUnit})`,
        type: "line",
        yAxisIndex: 1,
        smooth: 0.35,
        smoothMonotone: "x",
        showSymbol: false,
        symbol: "circle",
        symbolSize: 7,
        connectNulls: false,
        lineStyle: { width: 2.5, color: COLOR_ACCENT_AMBER },
        itemStyle: {
          color: COLOR_ACCENT_AMBER,
          borderColor: palette.pieBorderColor,
          borderWidth: 2,
        },
        areaStyle: {
          color: new graphic.LinearGradient(0, 0, 0, 1, [
            { offset: 0, color: "rgba(245, 158, 11, 0.16)" },
            { offset: 1, color: "rgba(245, 158, 11, 0)" },
          ]),
        },
        data: data.trend.map((p) =>
          p.trafficBytes === null ? null : Number((p.trafficBytes / divisor).toFixed(2)),
        ),
      },
    ],
  };

  trendChart.setOption(trendOption, true);
}

function renderPlatformChart() {
  const data = stats.value;
  if (!data || !platformChartEl.value) return;
  const palette = readThemePalette();
  if (!platformChart) {
    platformChart = initECharts(platformChartEl.value);
    platformChart.on("mouseover", (params: { data?: unknown }) => {
      const d = params.data as { key?: string } | undefined;
      hoveredPlatformKey.value = d?.key ?? null;
    });
    platformChart.on("mouseout", () => {
      hoveredPlatformKey.value = null;
    });
    platformChart.on("click", (params: { data?: unknown }) => {
      if (isContentTypeMode.value) return;
      const d = params.data as { key?: string } | undefined;
      if (d?.key) {
        togglePlatformFilter(d.key);
      }
    });
  }

  const contentMode = isContentTypeMode.value;
  const legendData = donutLegendItems.value;

  const platformOption: EChartsCoreOption = {
    animationDuration: 320,
    tooltip: {
      trigger: "item",
      confine: true,
      backgroundColor: "transparent",
      borderWidth: 0,
      padding: 0,
      extraCssText: palette.tooltipExtraCssText,
      textStyle: { color: palette.text, fontSize: 12 },
      formatter: (params: unknown) => {
        const item = params as {
          name?: string;
          value?: number;
          percent?: number;
          data?: { key?: string; trafficBytes?: number; color?: string };
        };
        const key = item.data?.key ?? "other";
        const traffic = formatTraffic(item.data?.trafficBytes ?? 0);
        const headerIcon = contentMode
          ? `<span style="width:9px;height:9px;border-radius:999px;background:${item.data?.color ?? COLOR_NEUTRAL_MUTED};display:inline-block;flex:0 0 auto"></span>`
          : platformIconHtml(key);
        const clickHint = contentMode
          ? ""
          : `<div style="margin-top:5px;font-size:10.5px;color:var(--muted-text)">点击下钻查看该平台内容类型</div>`;
        return `
          <div style="color:var(--app-text);min-width:146px">
            <div style="font-weight:700;margin-bottom:5px;color:var(--heading-text);display:flex;align-items:center;gap:6px">${headerIcon}<span>${item.name ?? ""}</span></div>
            <div style="display:flex;justify-content:space-between;gap:12px"><span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_VIDEO}数量</span><strong style="color:var(--heading-text)">${item.value ?? 0} 个 (${item.percent ?? 0}%)</strong></div>
            <div style="display:flex;justify-content:space-between;gap:12px;margin-top:2px"><span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_TRAFFIC}流量</span><strong style="color:var(--heading-text)">${traffic}</strong></div>
            ${clickHint}
          </div>
        `;
      },
    },
    series: [
      {
        name: donutCardTitle.value,
        type: "pie",
        radius: ["58%", "82%"],
        center: ["50%", "50%"],
        minAngle: 6,
        avoidLabelOverlap: true,
        itemStyle: {
          borderRadius: 5,
          borderColor: palette.pieBorderColor,
          borderWidth: 2,
        },
        label: { show: false },
        emphasis: {
          scale: true,
          scaleSize: 5,
        },
        data: legendData.map((item) => ({
          key: item.key,
          name: item.label,
          value: item.count,
          trafficBytes: item.trafficBytes,
          color: item.color,
          itemStyle: {
            color: item.color,
          },
        })),
      },
    ],
  };

  platformChart.setOption(platformOption, true);
}

function resolveResolutionColor(key: string): string | InstanceType<typeof graphic.LinearGradient> {
  if (key === "8k" || key === "4k" || key === "2k" || key === "1080p") {
    return new graphic.LinearGradient(0, 0, 1, 0, [
      { offset: 0, color: COLOR_BRAND_BLUE_SOFT },
      { offset: 1, color: COLOR_BRAND_BLUE },
    ]);
  }
  if (key === "720p" || key === "480p_below") {
    return COLOR_BRAND_BLUE_SOFT;
  }
  if (key === "audio_only") {
    return COLOR_AUDIO_MINT;
  }
  return COLOR_NEUTRAL_MUTED;
}

function renderResolutionChart() {
  const data = stats.value;
  if (!data || !resolutionChartEl.value) return;
  const palette = readThemePalette();
  if (!resolutionChart) {
    resolutionChart = initECharts(resolutionChartEl.value);
  }

  const totalCount = data.resolutions.reduce((sum, item) => sum + item.count, 0);
  const items: DownloadStatsBreakdownItem[] = [...data.resolutions].reverse();

  const resolutionOption: EChartsCoreOption = {
    animationDuration: 320,
    tooltip: {
      trigger: "axis",
      confine: true,
      axisPointer: {
        type: "shadow",
        shadowStyle: {
          color: palette.isLight ? "rgba(37, 99, 235, 0.05)" : "rgba(96, 165, 250, 0.08)",
        },
      },
      backgroundColor: "transparent",
      borderWidth: 0,
      padding: 0,
      extraCssText: palette.tooltipExtraCssText,
      textStyle: { color: palette.text, fontSize: 12 },
      formatter: (params: unknown) => {
        const list = Array.isArray(params) ? params : [];
        const idx = list[0]?.dataIndex ?? 0;
        const item = items[idx];
        if (!item) return "";
        const pct = totalCount > 0 ? ((item.count / totalCount) * 100).toFixed(1) : "0.0";
        const icon = item.key === "audio_only" ? SVG_ICON_AUDIO : SVG_ICON_SPARK;
        return `
          <div style="color:var(--app-text);min-width:142px">
            <div style="font-weight:700;margin-bottom:5px;color:var(--heading-text);display:flex;align-items:center;gap:6px">${icon}<span>${item.label}</span></div>
            <div style="display:flex;justify-content:space-between;gap:12px"><span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_VIDEO}数量</span><strong style="color:var(--heading-text)">${item.count} 个 (${pct}%)</strong></div>
            <div style="display:flex;justify-content:space-between;gap:12px;margin-top:2px"><span style="color:var(--muted-text);display:inline-flex;align-items:center;gap:5px">${SVG_ICON_TRAFFIC}流量</span><strong style="color:var(--heading-text)">${formatTraffic(item.trafficBytes)}</strong></div>
          </div>
        `;
      },
    },
    grid: {
      left: 72,
      right: 84,
      top: 8,
      bottom: 18,
    },
    xAxis: {
      type: "value",
      minInterval: 1,
      axisLabel: { color: palette.muted, fontSize: 11 },
      splitLine: { lineStyle: { color: palette.splitLine } },
    },
    yAxis: {
      type: "category",
      data: items.map((item) => item.label),
      axisLine: { lineStyle: { color: palette.border } },
      axisTick: { show: false },
      axisLabel: { color: palette.text, fontSize: 12 },
    },
    series: [
      {
        name: "视频数",
        type: "bar",
        barMaxWidth: 16,
        barMinHeight: 6,
        label: {
          show: true,
          position: "right",
          distance: 6,
          formatter: (params: { dataIndex?: number }) => {
            const idx = params.dataIndex ?? 0;
            const item = items[idx];
            if (!item) return "";
            const pct = totalCount > 0 ? ((item.count / totalCount) * 100).toFixed(1) : "0.0";
            return `{count|${item.count}} {pct|(${pct}%)}`;
          },
          rich: {
            count: {
              color: palette.heading,
              fontSize: 11.5,
              fontWeight: 700,
            },
            pct: {
              color: palette.muted,
              fontSize: 10.5,
              fontWeight: 500,
            },
          },
        },
        data: items.map((item) => ({
          value: item.count,
          itemStyle: {
            color: resolveResolutionColor(item.key),
            borderRadius: [0, 5, 5, 0],
          },
        })),
      },
    ],
  };

  resolutionChart.setOption(resolutionOption, true);
}

function renderCharts() {
  if (!stats.value) {
    disposeCharts();
    return;
  }
  renderTrendChart();
  renderPlatformChart();
  renderResolutionChart();
}

async function loadStats(
  range: DownloadStatsRange = activeRange.value,
  platform: DownloadStatsPlatform | null = activePlatformFilter.value,
) {
  const seq = ++loadSeq;
  loading.value = true;
  errorMessage.value = "";
  try {
    const result = await getDownloadStats(range, platform);
    if (seq !== loadSeq) return;
    stats.value = result;
    await nextTick();
    if (seq !== loadSeq) return;
    renderCharts();
  } catch (error) {
    if (seq !== loadSeq) return;
    errorMessage.value = `加载下载统计失败: ${String(error)}`;
  } finally {
    if (seq === loadSeq) {
      loading.value = false;
    }
  }
}

function selectRange(range: DownloadStatsRange) {
  if (activeRange.value === range && stats.value) return;
  activeRange.value = range;
  void loadStats(range, activePlatformFilter.value);
}

async function handleToggleRecording(event: Event) {
  const target = event.target as HTMLInputElement | null;
  if (!target || updatingRecording.value) return;
  const nextEnabled = target.checked;
  updatingRecording.value = true;
  try {
    const applied = await setDownloadStatsRecordingEnabled(nextEnabled);
    if (stats.value) {
      stats.value = { ...stats.value, recordingEnabled: applied };
    }
  } catch (error) {
    errorMessage.value = `更新统计开关失败: ${String(error)}`;
    target.checked = !nextEnabled;
  } finally {
    updatingRecording.value = false;
  }
}

function disarmResetConfirm() {
  resetConfirmArmed.value = false;
  if (resetConfirmTimer !== null) {
    window.clearTimeout(resetConfirmTimer);
    resetConfirmTimer = null;
  }
}

async function handleResetClick() {
  if (resetting.value) return;
  if (!resetConfirmArmed.value) {
    resetConfirmArmed.value = true;
    resetConfirmTimer = window.setTimeout(() => {
      resetConfirmArmed.value = false;
      resetConfirmTimer = null;
    }, 3000);
    return;
  }

  disarmResetConfirm();
  resetting.value = true;
  try {
    await resetDownloadStats();
    activePlatformFilter.value = null;
    await loadStats(activeRange.value, null);
  } catch (error) {
    errorMessage.value = `重置统计失败: ${String(error)}`;
  } finally {
    resetting.value = false;
  }
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    if (resetConfirmArmed.value) {
      disarmResetConfirm();
    } else if (!props.pageMode) {
      props.onClose?.();
    }
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
  window.addEventListener("resize", scheduleResizeCharts);
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver(() => scheduleResizeCharts());
    if (dialogShellEl.value) resizeObserver.observe(dialogShellEl.value);
    if (trendChartEl.value) resizeObserver.observe(trendChartEl.value);
    if (platformChartEl.value) resizeObserver.observe(platformChartEl.value);
    if (resolutionChartEl.value) resizeObserver.observe(resolutionChartEl.value);
  }
  if (typeof MutationObserver !== "undefined") {
    themeObserver = new MutationObserver(() => renderCharts());
    themeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme-background", "data-custom-theme-preset", "style"],
    });
  }
  void loadStats(activeRange.value, activePlatformFilter.value);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  window.removeEventListener("resize", scheduleResizeCharts);
  disarmResetConfirm();
  if (resizeRafId !== null) {
    window.cancelAnimationFrame(resizeRafId);
    resizeRafId = null;
  }
  resizeObserver?.disconnect();
  resizeObserver = null;
  themeObserver?.disconnect();
  themeObserver = null;
  disposeCharts();
});
</script>

<template>
  <Teleport to="body" :disabled="Boolean(pageMode)">
    <div
      :class="pageMode ? 'stats-page-host' : 'stats-dialog-backdrop'"
      @click="!pageMode && onClose?.()"
    >
      <div
        ref="dialogShellEl"
        class="stats-dialog-shell"
        :class="{ 'is-page-mode': pageMode }"
        :role="pageMode ? 'region' : 'dialog'"
        :aria-modal="pageMode ? undefined : 'true'"
        aria-label="下载统计"
        @click.stop
      >
        <header class="stats-dialog-header">
          <div class="stats-dialog-title-group">
            <span class="stats-dialog-logo" aria-hidden="true">📊</span>
            <div>
              <h2 class="stats-dialog-title">下载统计</h2>
              <p class="stats-dialog-subtitle">独立累计，清空历史记录不会丢失统计数据</p>
            </div>
          </div>

          <div class="stats-platform-switcher" role="tablist" aria-label="平台筛选">
            <button
              v-for="item in PLATFORM_FILTER_OPTIONS"
              :key="item.value ?? 'all'"
              type="button"
              class="stats-platform-switch-btn"
              :class="{ active: activePlatformFilter === item.value }"
              @click="selectPlatformFilter(item.value)"
            >
              <img
                v-if="item.value === 'bilibili'"
                :src="bilibiliLogo"
                alt="B站"
                class="stats-platform-switch-logo"
              />
              <img
                v-else-if="item.value === 'youtube'"
                :src="youtubeLogo"
                alt="YouTube"
                class="stats-platform-switch-logo"
              />
              <span>{{ item.label }}</span>
            </button>
          </div>

          <div class="stats-dialog-controls">
            <div class="stats-range-group" role="tablist" aria-label="统计时间范围">
              <button
                v-for="item in RANGE_OPTIONS"
                :key="item.value"
                type="button"
                class="stats-range-btn"
                :class="{ active: activeRange === item.value }"
                @click="selectRange(item.value)"
              >
                {{ item.label }}
              </button>
            </div>

            <button
              type="button"
              class="stats-icon-action"
              :disabled="loading"
              title="刷新统计"
              @click="loadStats(activeRange, activePlatformFilter)"
            >
              <svg viewBox="0 0 24 24" fill="none" :class="{ spinning: loading }">
                <path
                  d="M20 12a8 8 0 1 1-2.34-5.66L20 8.5M20 4v4.5h-4.5"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </button>

            <button
              v-if="!pageMode"
              type="button"
              class="stats-close-btn"
              aria-label="关闭下载统计"
              @click="onClose?.()"
            >
              关闭
            </button>
          </div>
        </header>

        <div class="stats-dialog-body">
          <p v-if="errorMessage" class="stats-error-banner">{{ errorMessage }}</p>

          <section class="stats-kpi-grid">
            <article class="stats-kpi-card stats-kpi-card-with-bar">
              <div class="stats-kpi-label-row">
                <span class="stats-kpi-label">🎬 成功下载视频</span>
                <img
                  v-if="activePlatformFilterLogo"
                  :src="activePlatformFilterLogo"
                  :alt="platformLabelText(activePlatformFilter ?? '')"
                  class="stats-kpi-platform-logo"
                />
              </div>
              <div class="stats-kpi-value-row">
                <strong class="stats-kpi-value">
                  {{ stats?.summary.finishedCount ?? 0 }}
                  <small>个</small>
                </strong>
                <span
                  v-if="videosDelta"
                  class="stats-delta-badge"
                  :class="`is-${videosDelta.direction}`"
                  :title="videosDelta.title"
                >
                  {{ videosDelta.text }}
                </span>
              </div>
              <span class="stats-kpi-meta">
                失败 {{ stats?.summary.failedCount ?? 0 }} · 取消 {{ stats?.summary.cancelledCount ?? 0 }}
              </span>
              <div v-if="kpiRatioSegments.hasData" class="stats-kpi-ratio-bar" aria-hidden="true">
                <span
                  v-if="kpiRatioSegments.biliPct > 0"
                  class="stats-kpi-ratio-bili"
                  :style="{ width: `${kpiRatioSegments.biliPct}%` }"
                ></span>
                <span
                  v-if="kpiRatioSegments.ytPct > 0"
                  class="stats-kpi-ratio-yt"
                  :style="{ width: `${kpiRatioSegments.ytPct}%` }"
                ></span>
              </div>
            </article>

            <article class="stats-kpi-card">
              <div class="stats-kpi-label-row">
                <span class="stats-kpi-label">💾 累计下载流量</span>
                <img
                  v-if="activePlatformFilterLogo"
                  :src="activePlatformFilterLogo"
                  :alt="platformLabelText(activePlatformFilter ?? '')"
                  class="stats-kpi-platform-logo"
                />
              </div>
              <div class="stats-kpi-value-row">
                <strong class="stats-kpi-value">
                  {{ formatTraffic(stats?.summary.totalTrafficBytes ?? 0) }}
                </strong>
                <span
                  v-if="trafficDelta"
                  class="stats-delta-badge"
                  :class="`is-${trafficDelta.direction}`"
                  :title="trafficDelta.title"
                >
                  {{ trafficDelta.text }}
                </span>
              </div>
              <div class="stats-kpi-meta-stack">
                <span class="stats-kpi-meta">
                  平均速度 {{ formatSpeed(stats?.summary.averageSpeedBytesPerSec ?? 0) }}
                </span>
                <span class="stats-kpi-meta">
                  最大速度 {{ formatSpeed(stats?.summary.maxSpeedBytesPerSec ?? 0) }}
                </span>
              </div>
            </article>

            <article class="stats-kpi-card">
              <div class="stats-kpi-label-row">
                <span class="stats-kpi-label">⏱️ 累计视频时长</span>
                <img
                  v-if="activePlatformFilterLogo"
                  :src="activePlatformFilterLogo"
                  :alt="platformLabelText(activePlatformFilter ?? '')"
                  class="stats-kpi-platform-logo"
                />
              </div>
              <strong class="stats-kpi-value">
                {{ formatDurationHuman(stats?.summary.totalDurationSeconds ?? 0) }}
              </strong>
              <span class="stats-kpi-meta stats-kpi-meta-flex">
                <span>下载耗时 {{ formatDurationHuman(stats?.summary.totalElapsedSeconds ?? 0) }}</span>
                <span v-if="efficiencyMultiplierText" class="stats-efficiency-badge" title="视频总时长 ÷ 下载总耗时">
                  <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
                    <path d="M9.3 1.5 3.6 8.8h4l-.9 5.7 5.7-7.3h-4l.9-5.7z" />
                  </svg>
                  {{ efficiencyMultiplierText }}
                </span>
              </span>
            </article>

            <article class="stats-kpi-card">
              <div class="stats-kpi-label-row">
                <span class="stats-kpi-label">✅ 下载成功率</span>
                <span class="stats-kpi-corner-icons">
                  <img
                    v-if="activePlatformFilterLogo"
                    :src="activePlatformFilterLogo"
                    :alt="platformLabelText(activePlatformFilter ?? '')"
                    class="stats-kpi-platform-logo"
                  />
                  <span class="stats-kpi-info-icon" aria-hidden="true" title="尝试数 = 成功 + 失败（手动取消不计入失败率）">
                    <svg viewBox="0 0 16 16" fill="none">
                      <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.3" />
                      <path d="M8 7.2v3.6M8 5.2h.01" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
                    </svg>
                  </span>
                </span>
              </div>
              <strong class="stats-kpi-value">
                {{ attemptedCount > 0 ? `${(stats?.summary.successRate ?? 0).toFixed(1)}%` : "--" }}
              </strong>
              <span class="stats-kpi-meta">
                {{ attemptedCount > 0 ? `成功 ${stats?.summary.finishedCount ?? 0} / 尝试 ${attemptedCount}` : "暂无完成记录" }}
              </span>
            </article>
          </section>

          <section class="stats-chart-card">
            <div class="stats-chart-head stats-chart-head-wrap">
              <div class="stats-chart-title-group">
                <h3>下载趋势（视频数与流量）</h3>
                <span class="stats-chart-hint">
                  {{ activeRange === "today" ? "按小时统计" : activeRange === "all" ? "自动按日/月聚合" : "按日统计" }}
                </span>
              </div>

              <div class="stats-trend-head-right">
                <div class="stats-inline-legend" aria-hidden="true">
                  <template v-if="trendViewMode === 'stacked' && !activePlatformFilter">
                    <span class="stats-inline-legend-item">
                      <i class="stats-legend-bar-dot" style="background: var(--stats-platform-bili)"></i>
                      B站
                    </span>
                    <span class="stats-inline-legend-item">
                      <i class="stats-legend-bar-dot" style="background: var(--stats-platform-yt)"></i>
                      YouTube
                    </span>
                  </template>
                  <span v-else class="stats-inline-legend-item">
                    <i class="stats-legend-bar-dot" style="background: var(--stats-brand-blue)"></i>
                    视频数
                  </span>
                  <span class="stats-inline-legend-item">
                    <i class="stats-legend-line-dot" style="background: var(--stats-accent-amber)"></i>
                    流量 ({{ trendTrafficUnit }})
                  </span>
                </div>

                <div
                  v-if="!activePlatformFilter"
                  class="stats-view-switcher"
                  role="tablist"
                  aria-label="趋势图视角"
                >
                  <button
                    type="button"
                    class="stats-view-switch-btn"
                    :class="{ active: trendViewMode === 'total' }"
                    @click="setTrendViewMode('total')"
                  >
                    总量趋势
                  </button>
                  <button
                    type="button"
                    class="stats-view-switch-btn"
                    :class="{ active: trendViewMode === 'stacked' }"
                    @click="setTrendViewMode('stacked')"
                  >
                    平台堆叠
                  </button>
                </div>
              </div>
            </div>
            <div class="stats-chart-canvas-wrap stats-chart-trend-wrap">
              <div ref="trendChartEl" class="stats-chart-canvas"></div>
              <div v-if="!loading && !hasAnyFinishedData" class="stats-chart-empty">
                当前时间范围内暂无已完成的下载数据
              </div>
            </div>
          </section>

          <section class="stats-subchart-grid">
            <article class="stats-chart-card">
              <div class="stats-chart-head">
                <div class="stats-chart-title-group">
                  <img
                    v-if="isContentTypeMode && activePlatformFilterLogo"
                    :src="activePlatformFilterLogo"
                    :alt="platformLabelText(activePlatformFilter ?? '')"
                    class="stats-chart-title-logo"
                  />
                  <h3>{{ donutCardTitle }}</h3>
                </div>
                <button
                  v-if="isContentTypeMode"
                  type="button"
                  class="stats-drill-back-btn"
                  @click="clearPlatformFilter"
                >
                  ← 返回全部
                </button>
                <span v-else class="stats-chart-hint">
                  {{ hasOtherPlatform ? "B站 / YouTube / 其他 · 点击下钻" : "B站 / YouTube · 点击下钻" }}
                </span>
              </div>
              <div v-if="!loading && donutLegendItems.length === 0" class="stats-chart-canvas-wrap stats-chart-sub-wrap">
                <div class="stats-chart-empty">
                  {{ isContentTypeMode ? "暂无该平台内容类型数据" : "暂无平台数据" }}
                </div>
              </div>
              <div v-else class="stats-platform-split">
                <div class="stats-platform-donut-wrap">
                  <div ref="platformChartEl" class="stats-chart-canvas"></div>
                  <div class="stats-donut-center" aria-hidden="true">
                    <strong
                      class="stats-donut-center-value"
                      :style="donutCenterSummary.color ? { color: donutCenterSummary.color } : undefined"
                    >
                      {{ donutCenterSummary.value }}
                    </strong>
                    <span class="stats-donut-center-label">{{ donutCenterSummary.label }}</span>
                  </div>
                </div>

                <ul class="stats-platform-legend" :aria-label="donutCardTitle">
                  <li
                    v-for="item in donutLegendItems"
                    :key="item.key"
                    class="stats-platform-legend-row"
                    :class="{ 'is-clickable': !isContentTypeMode }"
                    @mouseenter="highlightDonutSlice(item.key)"
                    @mouseleave="highlightDonutSlice(null)"
                    @click="!isContentTypeMode && togglePlatformFilter(item.key)"
                  >
                    <span class="stats-platform-legend-left">
                      <i class="stats-platform-legend-dot" :style="{ background: item.color }"></i>
                      <img
                        v-if="!isContentTypeMode && item.key === 'bilibili'"
                        :src="bilibiliLogo"
                        alt="B站"
                        class="stats-platform-legend-logo"
                      />
                      <img
                        v-else-if="!isContentTypeMode && item.key === 'youtube'"
                        :src="youtubeLogo"
                        alt="YouTube"
                        class="stats-platform-legend-logo"
                      />
                      <span class="stats-platform-legend-name">{{ item.label }}</span>
                    </span>
                    <span class="stats-platform-legend-right">
                      <strong>{{ item.count }} 个</strong>
                      <small>{{ item.percent }}%</small>
                    </span>
                  </li>
                </ul>
              </div>
            </article>

            <article class="stats-chart-card">
              <div class="stats-chart-head">
                <h3>清晰度分布</h3>
                <span class="stats-chart-hint">按已完成任务统计</span>
              </div>
              <div class="stats-chart-canvas-wrap stats-chart-sub-wrap">
                <div ref="resolutionChartEl" class="stats-chart-canvas"></div>
                <div v-if="!loading && (stats?.resolutions.length ?? 0) === 0" class="stats-chart-empty">
                  暂无清晰度数据
                </div>
              </div>
            </article>
          </section>
        </div>

        <footer class="stats-dialog-footer">
          <label class="stats-recording-toggle">
            <input
              type="checkbox"
              :checked="stats?.recordingEnabled ?? true"
              :disabled="updatingRecording || !stats"
              @change="handleToggleRecording"
            />
            <span>记录新的下载统计</span>
          </label>

          <div class="stats-footer-actions">
            <button
              type="button"
              class="stats-reset-ghost-btn"
              :class="{ armed: resetConfirmArmed }"
              :disabled="loading || resetting"
              @click="handleResetClick"
            >
              <svg viewBox="0 0 24 24" fill="none" aria-hidden="true">
                <path
                  d="M3 6h18M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2m-9 0h10l-.8 13a1.5 1.5 0 0 1-1.5 1.4H9.3a1.5 1.5 0 0 1-1.5-1.4L7 6Z"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
                <path
                  d="M10 11v5M14 11v5"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                />
              </svg>
              <span>{{ resetting ? "清空中..." : resetConfirmArmed ? "再次点击确认清空" : "重置统计" }}</span>
            </button>
          </div>
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped src="./DownloadStatsDialog.css"></style>
