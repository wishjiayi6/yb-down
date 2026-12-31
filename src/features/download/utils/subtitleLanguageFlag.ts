import { hasFlag } from "country-flag-icons";
import { ref } from "vue";

type FlagSvgMap = Record<string, string>;

const PRIMARY_LANG_TO_COUNTRY: Record<string, string> = {
  // 东亚 / 东南亚
  zh: "CN",
  cmn: "CN",
  yue: "CN",
  ug: "CN",
  bo: "CN",
  ja: "JP",
  jp: "JP",
  jpn: "JP",
  ko: "KR",
  kr: "KR",
  kor: "KR",
  vi: "VN",
  vie: "VN",
  th: "TH",
  tha: "TH",
  id: "ID",
  ind: "ID",
  jv: "ID",
  jw: "ID",
  su: "ID",
  ms: "MY",
  msa: "MY",
  may: "MY",
  tl: "PH",
  fil: "PH",
  ceb: "PH",
  my: "MM",
  mya: "MM",
  km: "KH",
  khm: "KH",
  lo: "LA",
  lao: "LA",
  mn: "MN",
  mon: "MN",
  hmn: "LA",

  // 英语 / 欧洲语言
  en: "US",
  eng: "US",
  fr: "FR",
  fra: "FR",
  fre: "FR",
  co: "FR",
  de: "DE",
  deu: "DE",
  ger: "DE",
  es: "ES",
  spa: "ES",
  ca: "ES",
  eu: "ES",
  gl: "ES",
  pt: "PT",
  por: "PT",
  it: "IT",
  ita: "IT",
  ru: "RU",
  rus: "RU",
  tt: "RU",
  ba: "RU",
  uk: "UA",
  ukr: "UA",
  be: "BY",
  bel: "BY",
  pl: "PL",
  pol: "PL",
  nl: "NL",
  nld: "NL",
  dut: "NL",
  fy: "NL",
  cs: "CZ",
  ces: "CZ",
  cze: "CZ",
  sk: "SK",
  slk: "SK",
  hu: "HU",
  hun: "HU",
  ro: "RO",
  ron: "RO",
  bg: "BG",
  bul: "BG",
  el: "GR",
  ell: "GR",
  gre: "GR",
  sv: "SE",
  swe: "SE",
  no: "NO",
  nb: "NO",
  nn: "NO",
  nor: "NO",
  da: "DK",
  dan: "DK",
  fi: "FI",
  fin: "FI",
  is: "IS",
  isl: "IS",
  et: "EE",
  est: "EE",
  lv: "LV",
  lav: "LV",
  lt: "LT",
  lit: "LT",
  hr: "HR",
  hrv: "HR",
  sr: "RS",
  srp: "RS",
  bs: "BA",
  sl: "SI",
  slv: "SI",
  sq: "AL",
  sqi: "AL",
  mk: "MK",
  mkd: "MK",
  mt: "MT",
  mlt: "MT",
  ga: "IE",
  gle: "IE",
  cy: "GB",
  gd: "GB",
  lb: "LU",

  // 南亚 / 中亚 / 西亚 / 中东
  hi: "IN",
  hin: "IN",
  ta: "IN",
  te: "IN",
  mr: "IN",
  gu: "IN",
  kn: "IN",
  ml: "IN",
  pa: "IN",
  or: "IN",
  as: "IN",
  bho: "IN",
  sa: "IN",
  bn: "BD",
  ben: "BD",
  ur: "PK",
  urd: "PK",
  sd: "PK",
  ne: "NP",
  nep: "NP",
  si: "LK",
  sin: "LK",
  dv: "MV",
  dz: "BT",
  ps: "AF",
  fa: "IR",
  fas: "IR",
  per: "IR",
  ku: "IQ",
  ar: "SA",
  ara: "SA",
  he: "IL",
  iw: "IL",
  yi: "IL",
  tr: "TR",
  tur: "TR",
  az: "AZ",
  aze: "AZ",
  ka: "GE",
  kat: "GE",
  hy: "AM",
  hye: "AM",
  kk: "KZ",
  kaz: "KZ",
  uz: "UZ",
  uzb: "UZ",
  ky: "KG",
  kir: "KG",
  tg: "TJ",
  tgk: "TJ",
  tk: "TM",
  tuk: "TM",

  // 非洲 / 美洲 / 大洋洲
  af: "ZA",
  zu: "ZA",
  xh: "ZA",
  nso: "ZA",
  ts: "ZA",
  st: "LS",
  sw: "KE",
  swa: "KE",
  am: "ET",
  om: "ET",
  ti: "ER",
  so: "SO",
  ha: "NG",
  ig: "NG",
  yo: "NG",
  ak: "GH",
  ee: "GH",
  rw: "RW",
  lg: "UG",
  ny: "MW",
  sn: "ZW",
  mg: "MG",
  ln: "CD",
  kri: "SL",
  ht: "HT",
  qu: "PE",
  ay: "BO",
  gn: "PY",
  haw: "US",
  mi: "NZ",
  sm: "WS"
};

let loadedFlags: FlagSvgMap | null = null;
let loadPromise: Promise<void> | null = null;
const encodedFlagUrlCache = new Map<string, string>();

/** 响应式标记：全量国旗模块异步加载完成后触发视图刷新 */
export const subtitleFlagsReady = ref(false);

/**
 * 懒加载 `country-flag-icons/string/3x2`（全球 250+ ISO 国家/地区矢量国旗），
 * 仅在首次打开字幕弹窗时加载，不影响应用启动速度。
 */
export async function ensureSubtitleFlagsLoaded(): Promise<void> {
  if (loadedFlags) {
    subtitleFlagsReady.value = true;
    return;
  }
  if (!loadPromise) {
    loadPromise = import("country-flag-icons/string/3x2")
      .then((mod) => {
        loadedFlags = mod as unknown as FlagSvgMap;
        subtitleFlagsReady.value = true;
      })
      .catch(() => {
        // 加载失败时静默回退到 🌐 地球图标
      })
      .finally(() => {
        loadPromise = null;
      });
  }
  return loadPromise;
}

/**
 * 从字幕选项值（如 `manual:zh-Hans`、`auto:es-MX`、`en-GB`、`ai-zh`）解析 ISO 3166-1 两位国家码。
 * 支持两级解析：
 * 1. 先识别显式地区后缀（如 `es-MX` -> `MX`、`fr-CA` -> `CA`、`en-AU` -> `AU`），覆盖全球 250+ 国家/地区；
 * 2. 再按主语言码映射（覆盖 YouTube / B 站 140+ 常见与小语种字幕）。
 */
export function resolveSubtitleCountryCode(optionValue: string): string | null {
  const normalized = optionValue
    .trim()
    .toLowerCase()
    .replace(/^(manual|auto):/, "")
    .replace(/^ai-/, "")
    .replace(/_/g, "-");
  if (!normalized) {
    return null;
  }

  const parts = normalized.split("-").filter(Boolean);
  const primary = parts[0] ?? "";
  if (!primary) {
    return null;
  }

  // 中文变体（zh-Hans / zh-Hant / zh-CN / zh-HK / zh-TW）统一使用 CN
  if (primary === "zh" || primary === "cmn" || primary === "yue") {
    return "CN";
  }

  if (normalized === "en-uk") {
    return "GB";
  }
  if (normalized === "es-419") {
    return "MX";
  }

  // 提取任意有效的 2 位 ISO 地区子标签（如 es-MX、fr-CA、en-AU、ar-EG、de-AT、pt-BR）
  for (let i = 1; i < parts.length; i += 1) {
    const candidate = parts[i].toUpperCase();
    if (/^[A-Z]{2}$/.test(candidate) && hasFlag(candidate)) {
      return candidate;
    }
  }

  const mapped = PRIMARY_LANG_TO_COUNTRY[primary];
  if (mapped && hasFlag(mapped)) {
    return mapped;
  }

  // 如果原始值本身就是有效两位国家码，也允许兜底匹配
  if (parts.length === 1 && /^[a-z]{2}$/.test(primary)) {
    const upper = primary.toUpperCase();
    if (hasFlag(upper)) {
      return upper;
    }
  }

  return null;
}

/**
 * 返回字幕选项对应的 SVG 国旗 Data URL（Windows 与 macOS 均可清晰渲染）；
 * 国旗包尚未就绪或无对应国家（如世界语 `eo`）时返回 null，由调用方显示 `🌐` 兜底。
 */
export function getSubtitleFlagUrl(optionValue: string): string | null {
  // 读取响应式 ref，确保异步加载完成后 Vue 自动刷新图片
  if (!subtitleFlagsReady.value || !loadedFlags) {
    return null;
  }
  const code = resolveSubtitleCountryCode(optionValue);
  if (!code) {
    return null;
  }
  const cached = encodedFlagUrlCache.get(code);
  if (cached) {
    return cached;
  }
  const svg = loadedFlags[code];
  if (!svg) {
    return null;
  }
  const dataUrl = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
  encodedFlagUrlCache.set(code, dataUrl);
  return dataUrl;
}
