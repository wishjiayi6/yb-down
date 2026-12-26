/**
 * 从文本中提取第一个受支持的下载链接。
 * 支持的链接来源包括：bilibili.com、b23.tv、youtube.com、youtu.be。
 * 按优先顺序逐一匹配，返回第一个匹配到的 URL。
 *
 * @param text - 待提取的文本内容
 * @returns 匹配到的 URL 字符串，若无匹配则返回空字符串
 */
export function extractSupportedClipboardUrl(text: string) {
  const normalized = text.trim();
  if (!normalized) return "";

  const sanitizeMatchedUrl = (value: string) => value
    .split(/[\u3000\s"'<>()[\]{}，。！？；：、】【、,]+/u)[0]
    .replace(/[),.;!?]+$/u, "")
    .trim();

  const patterns = [
    /(https?:\/\/space\.bilibili\.com\/[^\s]+)/i,
    /(https?:\/\/(?:www\.|m\.)?bilibili\.com\/[^\s]+)/i,
    /(https?:\/\/b23\.tv\/[^\s]+)/i,
    /(https?:\/\/(?:www\.|m\.|music\.)?youtube\.com\/[^\s]+)/i,
    /(https?:\/\/youtu\.be\/[^\s]+)/i
  ];

  for (const pattern of patterns) {
    const matched = normalized.match(pattern);
    if (matched?.[1]) {
      return sanitizeMatchedUrl(matched[1]);
    }
  }

  return "";
}

/**
 * 解析哔哩哔哩视频 URL 中的选集目标信息。
 * 提取 BV/AV 号，或番剧/影视剧/课程的 ep/ss 号，以及分页参数（p 参数）。
 *
 * @param url - 哔哩哔哩视频 URL
 * @returns 包含标准化视频 ID（小写）和可选分页号的对象，解析失败返回 null
 */
function parseBilibiliSelectionTarget(url: string) {
  const trimmed = url.trim();
  if (!trimmed) return null;

  try {
    const parsed = new URL(trimmed);
    const hostname = parsed.hostname.toLowerCase();
    if (!hostname.includes("bilibili.com")) {
      return null;
    }

    const rawId = parsed.pathname.match(/\/video\/([^/?#]+)/i)?.[1]?.trim()
      ?? parsed.pathname.match(/\/bangumi\/play\/((?:ep|ss)\d+)/i)?.[1]?.trim()
      ?? parsed.pathname.match(/\/cheese\/play\/((?:ep|ss)\d+)/i)?.[1]?.trim();
    if (!rawId) {
      return null;
    }

    const normalizedId = rawId.toLowerCase();
    if (!/^bv[0-9a-z]+$/i.test(rawId) && !/^av\d+$/i.test(rawId) && !/^(?:ep|ss)\d+$/i.test(rawId)) {
      return null;
    }

    const pageValue = parsed.searchParams.get("p")?.trim();
    const page = pageValue && /^\d+$/.test(pageValue) ? Number(pageValue) : undefined;

    return {
      id: normalizedId,
      page
    };
  } catch {
    return null;
  }
}

/**
 * 判断两个哔哩哔哩 URL 是否指向同一合集/选集中的同一视频条目。
 * 当两个 URL 的视频 ID（BV/AV 号）相同，且分页参数一致（或均无分页参数）时返回 true。
 *
 * @param sourceUrl - 来源视频 URL
 * @param entryUrl - 合集条目 URL
 * @returns 如果两者指向同一视频条目返回 true，否则返回 false
 */
export function isMatchedBilibiliCollectionEntry(sourceUrl: string, entryUrl: string) {
  const source = parseBilibiliSelectionTarget(sourceUrl);
  const entry = parseBilibiliSelectionTarget(entryUrl);
  if (!source || !entry || source.id !== entry.id) {
    return false;
  }

  if (source.page !== undefined || entry.page !== undefined) {
    return source.page === entry.page;
  }

  return true;
}

function matchesDomain(hostname: string, domain: string) {
  return hostname === domain || hostname.endsWith(`.${domain}`);
}

function extractUrlHostname(url: string) {
  const trimmed = url.trim();
  if (!trimmed) return "";
  try {
    return new URL(trimmed).hostname.toLowerCase();
  } catch {
    if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed)) {
      try {
        return new URL(`https://${trimmed}`).hostname.toLowerCase();
      } catch {
        return "";
      }
    }
    return "";
  }
}

/**
 * 判断给定 URL 是否为哔哩哔哩来源链接。
 * 检测 URL 的主机名是否属于 bilibili.com 或 b23.tv。
 *
 * @param url - 待检测的 URL
 * @returns 如果是哔哩哔哩链接返回 true，否则返回 false
 */
export function isBilibiliSourceUrl(url: string) {
  const hostname = extractUrlHostname(url);
  if (!hostname) return false;
  return matchesDomain(hostname, "bilibili.com") || matchesDomain(hostname, "b23.tv");
}

/**
 * 判断给定 URL 是否为 B 站番剧/影视剧/课程播放页链接。
 */
export function isBilibiliBangumiSourceUrl(url: string) {
  const normalized = url.trim().toLowerCase();
  return normalized.includes("/bangumi/play/ep")
    || normalized.includes("/bangumi/play/ss")
    || normalized.includes("/cheese/play/ep")
    || normalized.includes("/cheese/play/ss");
}

/**
 * 判断给定 URL 是否为 B 站 UP 空间链接。
 */
export function isBilibiliSpaceSourceUrl(url: string) {
  const normalized = url.trim().toLowerCase();
  return normalized.includes("space.bilibili.com/")
    && !normalized.includes("/pugv")
    && !normalized.includes("/bangumi");
}

/**
 * 解析 B 站 UP 空间链接中明确指定的直接解析范围。
 * - `space.bilibili.com/<mid>/lists` 根页（不含具体合集/系列 ID）→ `"lists"`（全部合集和系列）
 * - `space.bilibili.com/<mid>/upload/video` 或 `/video` → `"videos"`（全部投稿视频）
 */
export function resolveBilibiliSpaceDirectParseScope(url: string): "lists" | "videos" | null {
  if (!isBilibiliSpaceSourceUrl(url)) {
    return null;
  }

  try {
    const parsed = new URL(url.trim());
    const host = parsed.hostname.toLowerCase();
    if (!host.includes("space.bilibili.com")) {
      return null;
    }
    const segments = parsed.pathname.split("/").filter(Boolean);
    if (segments.length === 2 && /^\d+$/.test(segments[0])) {
      const tab = segments[1].toLowerCase();
      if (tab === "lists") {
        return "lists";
      }
      if (tab === "video") {
        return "videos";
      }
    }
    if (
      segments.length === 3
      && /^\d+$/.test(segments[0])
      && segments[1].toLowerCase() === "upload"
      && segments[2].toLowerCase() === "video"
    ) {
      return "videos";
    }
    return null;
  } catch {
    const normalized = url.trim().toLowerCase().split(/[?#]/)[0].replace(/\/+$/, "");
    if (/space\.bilibili\.com\/\d+\/lists$/.test(normalized)) {
      return "lists";
    }
    if (/space\.bilibili\.com\/\d+\/(?:upload\/)?video$/.test(normalized)) {
      return "videos";
    }
    return null;
  }
}

/**
 * 判断给定 URL 是否为 B 站个人课题页链接。
 */
export function isBilibiliPugvSpaceSourceUrl(url: string) {
  const normalized = url.trim().toLowerCase();
  return normalized.includes("space.bilibili.com/") && normalized.includes("/pugv");
}

/**
 * 判断给定 URL 是否为 B 站个人追番/追剧页链接。
 */
export function isBilibiliBangumiSpaceSourceUrl(url: string) {
  const normalized = url.trim().toLowerCase();
  return normalized.includes("space.bilibili.com/") && normalized.includes("/bangumi");
}

/**
 * 判断给定 URL 是否为 B 站个人收藏链接。
 */
export function isBilibiliFavoriteSourceUrl(url: string) {
  if (!isBilibiliSourceUrl(url)) {
    return false;
  }

  try {
    const parsed = new URL(url.trim());
    const host = parsed.hostname.toLowerCase();
    const path = parsed.pathname.toLowerCase();
    return path.includes("/list/ml")
      || path.includes("/medialist/play/ml")
      || (host.includes("space.bilibili.com") && path.includes("/favlist"))
      || parsed.searchParams.has("fid")
      || parsed.searchParams.has("media_id");
  } catch {
    const normalized = url.trim().toLowerCase();
    return normalized.includes("/list/ml")
      || normalized.includes("/medialist/play/ml")
      || (normalized.includes("space.bilibili.com/") && normalized.includes("/favlist"))
      || normalized.includes("fid=")
      || normalized.includes("media_id=");
  }
}

/**
 * 判断给定 URL 是否为 B 站收藏夹根页链接。
 * 仅匹配 `space.bilibili.com/<mid>/favlist` 这种不带具体 `fid/media_id` 的入口。
 */
export function isBilibiliFavoriteRootSourceUrl(url: string) {
  if (!isBilibiliFavoriteSourceUrl(url)) {
    return false;
  }

  try {
    const parsed = new URL(url.trim());
    const host = parsed.hostname.toLowerCase();
    const path = parsed.pathname.toLowerCase();
    return host.includes("space.bilibili.com")
      && path.includes("/favlist")
      && !parsed.searchParams.has("fid")
      && !parsed.searchParams.has("media_id");
  } catch {
    const normalized = url.trim().toLowerCase();
    return normalized.includes("space.bilibili.com/")
      && normalized.includes("/favlist")
      && !normalized.includes("fid=")
      && !normalized.includes("media_id=");
  }
}

/**
 * 判断给定 URL 是否为 YouTube 来源链接。
 * 检测 URL 的主机名是否属于 youtube.com 或 youtu.be。
 *
 * @param url - 待检测的 URL
 * @returns 如果是 YouTube 链接返回 true，否则返回 false
 */
export function isYoutubeSourceUrl(url: string) {
  const hostname = extractUrlHostname(url);
  if (!hostname) return false;
  return matchesDomain(hostname, "youtube.com") || matchesDomain(hostname, "youtu.be");
}

/**
 * 判断给定 URL 是否可能是 YouTube 合集/播放列表链接。
 * 首先检查是否为 YouTube 来源，然后检测 URL 中是否包含 "list" 参数或 "/playlist" 路径。
 *
 * @param url - 待检测的 URL
 * @returns 如果可能是 YouTube 合集/播放列表链接返回 true，否则返回 false
 */
export function isLikelyYoutubeCollectionUrl(url: string) {
  if (!isYoutubeSourceUrl(url)) {
    return false;
  }

  try {
    const parsed = new URL(url.trim());
    const path = parsed.pathname.toLowerCase();
    const segments = path.split("/").filter(Boolean);
    const secondSegment = segments[1] ?? "";

    if (parsed.searchParams.has("list") || path.includes("/playlist")) {
      return true;
    }

    if (
      path.startsWith("/@")
      || path.startsWith("/channel/")
      || path.startsWith("/c/")
      || path.startsWith("/user/")
    ) {
      return true;
    }

    return ["videos", "streams", "shorts", "featured", "live"].includes(secondSegment);
  } catch {
    const normalized = url.trim().toLowerCase();
    return normalized.includes("list=")
      || normalized.includes("/playlist")
      || normalized.includes("/@")
      || normalized.includes("/channel/")
      || normalized.includes("/c/")
      || normalized.includes("/user/");
  }
}

/**
 * 判断给定 URL 是否为非频道型 YouTube 播放列表链接。
 * 仅匹配独立播放列表入口，不包含频道主页或频道分区页。
 */
export function isYoutubePlaylistSourceUrl(url: string) {
  if (!isYoutubeSourceUrl(url)) {
    return false;
  }

  try {
    const parsed = new URL(url.trim());
    const path = parsed.pathname.toLowerCase();
    return parsed.searchParams.has("list") || path.includes("/playlist");
  } catch {
    const normalized = url.trim().toLowerCase();
    return normalized.includes("list=") || normalized.includes("/playlist");
  }
}

/**
 * 判断给定 URL 是否为 YouTube 频道入口链接。
 */
export function isYoutubeChannelSourceUrl(url: string) {
  if (!isYoutubeSourceUrl(url)) {
    return false;
  }

  try {
    const parsed = new URL(url.trim());
    const path = parsed.pathname.toLowerCase();
    return path.startsWith("/@")
      || path.startsWith("/channel/")
      || path.startsWith("/c/")
      || path.startsWith("/user/");
  } catch {
    const normalized = url.trim().toLowerCase();
    return normalized.includes("/@")
      || normalized.includes("/channel/")
      || normalized.includes("/c/")
      || normalized.includes("/user/");
  }
}

/**
 * 从 YouTube 频道子页链接中推断可直接使用的解析范围。
 * 仅对 `/videos`、`/shorts`、`/playlists` 返回明确范围，其余频道入口返回 null。
 */
export function resolveYoutubeChannelDirectParseScope(url: string) {
  if (!isYoutubeChannelSourceUrl(url)) {
    return null;
  }

  try {
    const parsed = new URL(url.trim());
    const segments = parsed.pathname
      .toLowerCase()
      .split("/")
      .filter(Boolean);
    const firstSegment = segments[0] ?? "";
    const tabSegment = firstSegment.startsWith("@")
      ? (segments[1] ?? "")
      : ["channel", "c", "user"].includes(firstSegment)
        ? (segments[2] ?? "")
        : "";

    if (tabSegment === "videos") {
      return "videos";
    }
    if (tabSegment === "shorts") {
      return "shorts";
    }
    if (tabSegment === "playlists") {
      return "playlists";
    }

    return null;
  } catch {
    const normalized = url.trim().toLowerCase();
    if (normalized.includes("/videos")) {
      return "videos";
    }
    if (normalized.includes("/shorts")) {
      return "shorts";
    }
    if (normalized.includes("/playlists")) {
      return "playlists";
    }
    return null;
  }
}
