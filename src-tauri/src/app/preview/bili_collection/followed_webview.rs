#[cfg(target_os = "windows")]
use std::collections::HashSet;
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(target_os = "windows")]
use tauri::AppHandle;
#[cfg(target_os = "windows")]
use uuid::Uuid;

#[cfg(target_os = "windows")]
use crate::app::models::{DownloadRequest, SelectedEntry};
#[cfg(target_os = "windows")]
use crate::app::{youtube_probe_webview_data_dir, BILI_USER_AGENT};
#[cfg(target_os = "windows")]
use super::{
    build_selected_entry_from_bilibili_url,
    extract_bilibili_followed_root_favlist_candidates_from_api,
    BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX,
};

#[cfg(target_os = "windows")]
pub(in crate::app::preview) struct BiliFollowedCollectionWebviewHint {
    pub(super) urls: Vec<String>,
    pub(super) selected_title: Option<String>,
    pub(super) selected_node_by_active_text: Option<String>,
    pub(super) scoped_root_count: Option<u64>,
    pub(super) sidebar_candidates: Vec<String>,
    pub(super) section_candidates: Vec<String>,
    pub(super) api_candidates: Vec<String>,
}

#[cfg(target_os = "windows")]
pub(in crate::app::preview) fn is_bilibili_followed_collection_webview_hint_ready(
    hint: &BiliFollowedCollectionWebviewHint,
) -> bool {
    if hint.selected_title.is_some() && hint.scoped_root_count.unwrap_or(0) == 0 {
        return false;
    }
    if !hint.section_candidates.is_empty() {
        return true;
    }
    if !hint.sidebar_candidates.is_empty()
        && (hint.selected_title.is_some() || hint.selected_node_by_active_text.is_some())
    {
        return true;
    }
    hint.urls.len() > 3
}

#[cfg(target_os = "windows")]
pub(in crate::app::preview) fn parse_bilibili_followed_collection_hint_value(
    payload: &str,
) -> Option<BiliFollowedCollectionWebviewHint> {
    let decoded = urlencoding::decode(payload).ok()?;
    let value: serde_json::Value = serde_json::from_str(decoded.as_ref()).ok()?;
    let urls = value
        .get("urls")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let selected_title = value
        .get("selectedTitle")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let selected_node_by_active_text = value
        .get("selectedNodeByActiveText")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let scoped_root_count = value
        .get("scopedRootCount")
        .and_then(serde_json::Value::as_u64);
    let sidebar_candidates = value
        .get("sidebarCandidates")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let section_candidates = value
        .get("sectionCandidates")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let api_candidates = value
        .get("apiCandidates")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(BiliFollowedCollectionWebviewHint {
        urls,
        selected_title,
        selected_node_by_active_text,
        scoped_root_count,
        sidebar_candidates,
        section_candidates,
        api_candidates,
    })
}

#[cfg(target_os = "windows")]
pub(in crate::app::preview) fn parse_bilibili_followed_collection_hint_from_window<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
) -> Option<BiliFollowedCollectionWebviewHint> {
    if let Some(hint) = window
        .url()
        .ok()
        .map(|value| value.to_string())
        .and_then(|current_url| {
            current_url
                .split('#')
                .nth(1)
                .and_then(|value| value.strip_prefix(BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX))
                .and_then(parse_bilibili_followed_collection_hint_value)
        })
    {
        return Some(hint);
    }

    window.title().ok().and_then(|title| {
        title
            .split(BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX)
            .nth(1)
            .and_then(parse_bilibili_followed_collection_hint_value)
    })
}

#[cfg(target_os = "windows")]
pub(in crate::app::preview) async fn fetch_bilibili_followed_collection_entries_via_webview_async(
    app: &AppHandle,
    request: &DownloadRequest,
    favorite_folder_title: Option<String>,
) -> Option<Vec<SelectedEntry>> {
    let external_url = reqwest::Url::parse(&request.url).ok()?;
    let label = format!("bili-followed-collection-probe-{}", Uuid::new_v4());
    let window =
        tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(external_url))
            .title("Bilibili Followed Collection Probe")
            .data_directory(youtube_probe_webview_data_dir())
            .inner_size(1280.0, 900.0)
            .visible(false)
            .focused(false)
            .skip_taskbar(true)
            .build()
            .ok()?;

    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let script = format!(
            r##"
(() => {{
  try {{
    const folderId = new URLSearchParams(location.search).get("fid") || "";
    const html = document.documentElement?.outerHTML || "";
    const allNodes = Array.from(document.querySelectorAll("*"));
    const candidates = new Set();
    const normalizeText = (value) => (value || "").replace(/\s+/g, " ").trim();
    const extractTitle = (value) => normalizeText(value)
      .replace(/^合集·/, "")
      .replace(/\s+\d+\s*(个视频)?\s*$/, "")
      .trim();
    const push = (value) => {{
      if (typeof value !== "string") return;
      const trimmed = value.trim();
      if (!trimmed) return;
      if (
        trimmed.startsWith("https://www.bilibili.com/video/") ||
        trimmed.startsWith("https://www.bilibili.com/bangumi/play/") ||
        trimmed.startsWith("https://www.bilibili.com/cheese/play/") ||
        trimmed.includes("/lists/")
      ) {{
        candidates.add(trimmed);
      }}
    }};

    const nodeTextScore = (value) => {{
      const text = normalizeText(value);
      if (!text) return -1;
      if (text.length > 80) return -1;
      if (
        /^主页$/.test(text) ||
        /^动态$/.test(text) ||
        /^投稿\d*$/.test(text) ||
        /^合集和系列\d*$/.test(text) ||
        /^收藏\d*$/.test(text) ||
        /^追番追剧$/.test(text) ||
        /^关注数\d+$/.test(text) ||
        /^粉丝数\d+$/.test(text) ||
        /^TA创建的收藏夹$/.test(text) ||
        /^TA追的合集\/收藏夹$/.test(text)
      ) return -1;
      let score = 0;
      if (/\d+\s*$/.test(text)) score += 3;
      if (text.includes("合集·")) score += 2;
       if (/^[^\d]{{2,20}}\s+\d+\s*$/.test(text)) score += 4;
      if (text.length <= 24) score += 2;
      return score;
    }};
    const unique = (values) => {{
      const seen = new Set();
      const output = [];
      for (const value of values) {{
        const normalized = normalizeText(value);
        if (!normalized || seen.has(normalized)) continue;
        seen.add(normalized);
        output.push(normalized);
      }}
      return output;
    }};
    const nodeIdentity = (node) => {{
      const attrs = Array.from(node.attributes || []).map((attr) => `${{attr.name}}=${{attr.value}}`).join(" ");
      return `${{node.tagName || ""}} ${{node.id || ""}} ${{node.className || ""}} ${{attrs}}`;
    }};
    const isActiveLikeNode = (node) => {{
      const identity = nodeIdentity(node).toLowerCase();
      return identity.includes("active")
        || identity.includes("current")
        || identity.includes("selected")
        || identity.includes("checked")
        || node.getAttribute?.("aria-current") === "true"
        || node.getAttribute?.("aria-selected") === "true";
    }};
    const selectedNodeByFolderId = folderId
      ? allNodes.find((node) => nodeIdentity(node).includes(folderId))
      : null;
    const selectedNodeByActive = allNodes
      .filter((node) => isActiveLikeNode(node))
      .sort((left, right) => nodeTextScore(right.textContent || "") - nodeTextScore(left.textContent || ""))[0] || null;
    const selectedTitle = extractTitle(
      selectedNodeByFolderId?.textContent ||
      selectedNodeByActive?.textContent ||
      ""
    );
    const preferredCollectionTitle = selectedTitle ? `合集·${{selectedTitle}}` : "";
    const blockNodes = Array.from(document.querySelectorAll("div,section,li,article"));
    const sidebarCandidates = unique(
      allNodes
        .map((node) => normalizeText(node.textContent || ""))
        .filter((text) => text && text.length <= 40)
        .filter((text) => /\d+\s*$/.test(text))
        .filter((text) => nodeTextScore(text) >= 0)
        .slice(0, 30)
    );
    const sectionCandidates = unique(
      blockNodes
        .map((node) => normalizeText(node.textContent || ""))
        .filter((text) => text && text.includes("合集·"))
        .filter((text) => /(\d+)\s*个视频/.test(text))
        .filter((text) => text.length <= 120)
        .slice(0, 30)
    );
    const apiCandidates = unique(
      (performance.getEntriesByType?.("resource") || [])
        .map((entry) => entry.name || "")
        .filter((name) => typeof name === "string" && name)
        .filter((name) =>
          name.includes("api.bilibili.com") ||
          name.includes("/favlist") ||
          name.includes("collect") ||
          name.includes("series") ||
          name.includes("season") ||
          name.includes("folder")
        )
        .slice(0, 60)
    );

    let scopedRoots = [];
    if (selectedTitle) {{
      scopedRoots = blockNodes
        .filter((node) => {{
          const text = normalizeText(node.textContent || "");
          if (preferredCollectionTitle) {{
            return text.includes(preferredCollectionTitle);
          }}
          return text.includes(selectedTitle);
        }})
        .filter((node) => Array.from(node.querySelectorAll("a[href]")).some((item) => {{
          const href = item.href || "";
          return href.includes("/video/") || href.includes("/bangumi/play/") || href.includes("/cheese/play/");
        }}));
    }}

    const scopedAnchors = scopedRoots.length > 0
      ? scopedRoots.flatMap((node) => Array.from(node.querySelectorAll("a[href]")))
      : Array.from(document.querySelectorAll("a[href]"));

    for (const node of scopedAnchors) {{
      push(node.href || "");
    }}

    const htmlPatterns = [
      /https:\/\/www\.bilibili\.com\/video\/BV[0-9A-Za-z]+/g,
      /https:\/\/www\.bilibili\.com\/bangumi\/play\/(?:ss|ep)\d+/g,
      /https:\/\/www\.bilibili\.com\/cheese\/play\/(?:ss|ep)\d+/g,
      /https:\/\/space\.bilibili\.com\/\d+\/lists\/\d+/g,
      /\/video\/BV[0-9A-Za-z]+/g,
      /\/bangumi\/play\/(?:ss|ep)\d+/g,
      /\/cheese\/play\/(?:ss|ep)\d+/g,
      /\/\d+\/lists\/\d+/g
    ];
    const scopedHtml = scopedRoots.length > 0
      ? scopedRoots.map((node) => node.outerHTML || "").join("\n")
      : html;
    for (const pattern of htmlPatterns) {{
      const matches = scopedHtml.match(pattern) || [];
      for (const value of matches) {{
        if (value.startsWith("/")) {{
          if (value.includes("/lists/")) {{
            push(`https://space.bilibili.com${{value}}`);
          }} else {{
            push(`https://www.bilibili.com${{value}}`);
          }}
        }} else {{
          push(value);
        }}
      }}
    }}

    const payload = encodeURIComponent(JSON.stringify({{
      title: (document.title || "").trim(),
      url: location.href || "",
      folderId,
      selectedTitle,
      selectedNodeByFolderIdText: normalizeText(selectedNodeByFolderId?.textContent || ""),
      selectedNodeByActiveText: normalizeText(selectedNodeByActive?.textContent || ""),
      scopedRootCount: scopedRoots.length,
      sidebarCandidates,
      sectionCandidates,
      apiCandidates,
      urls: Array.from(candidates).slice(0, 200)
    }}));
    history.replaceState(null, "", location.pathname + location.search + "#{}" + payload);
  }} catch (_) {{}}
}})();
"##,
            BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX
        );
        let _ = window.eval(&script);
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Some(hint) = parse_bilibili_followed_collection_hint_from_window(&window) {
            if !is_bilibili_followed_collection_webview_hint_ready(&hint) {
                continue;
            }
            let _ = window.close();
            let mut seen = HashSet::new();
            let entries = hint
                .urls
                .into_iter()
                .filter(|url| seen.insert(url.clone()))
                .map(|url| {
                    build_selected_entry_from_bilibili_url(&url, favorite_folder_title.clone())
                })
                .collect::<Vec<_>>();
            return (!entries.is_empty()).then_some(entries);
        }
    }

    let fallback = parse_bilibili_followed_collection_hint_from_window(&window).map(|hint| {
        let mut seen = HashSet::new();
        hint.urls
            .into_iter()
            .filter(|url| seen.insert(url.clone()))
            .map(|url| build_selected_entry_from_bilibili_url(&url, favorite_folder_title.clone()))
            .collect::<Vec<_>>()
    });
    let _ = window.close();
    fallback.filter(|entries| !entries.is_empty())
}

#[cfg(target_os = "windows")]
pub(in crate::app::preview) async fn fetch_bilibili_followed_collection_urls_via_webview_async(
    app: &AppHandle,
    request: &DownloadRequest,
) -> Vec<String> {
    let Ok(target_url) = request.url.parse() else {
        return Vec::new();
    };
    let label = format!(
        "bili-followed-root-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or_default()
    );
    let window = match tauri::WebviewWindowBuilder::new(
        app,
        &label,
        tauri::WebviewUrl::External(target_url),
    )
    .title("bili-followed-root")
    .visible(false)
    .focused(false)
    .incognito(false)
    .data_directory(youtube_probe_webview_data_dir())
    .user_agent(BILI_USER_AGENT)
    .build()
    {
        Ok(window) => window,
        Err(_error) => {
            return Vec::new();
        }
    };

    tokio::time::sleep(Duration::from_secs(5)).await;
    let script = format!(
        r##"
(() => {{
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const normalizeText = (value) => String(value || "").replace(/\s+/g, " ").trim();
  const publishHint = (payload) => {{
    const encoded = encodeURIComponent(JSON.stringify(payload));
    try {{
      history.replaceState(null, "", location.pathname + location.search + "#{}" + encoded);
    }} catch (_error) {{}}
    try {{
      document.title = "{}" + encoded;
    }} catch (_error) {{}}
  }};
  const normalizeUrl = (value) => {{
    const text = String(value || "").trim();
    if (!text) return "";
    if (text.startsWith("//")) return `https:${{text}}`;
    if (text.startsWith("/")) return `https://space.bilibili.com${{text}}`;
    return text;
  }};
  const resolveMid = () => {{
    const match = location.pathname.match(/\/(\d+)\/favlist/);
    return match ? match[1] : "";
  }};
  const pushFavlistUrl = (output, seen, value) => {{
    const normalized = normalizeUrl(value);
    if (!normalized) return;
    if (!normalized.includes("/favlist")) return;
    if (!normalized.includes("fid=")) return;
    if (seen.has(normalized)) return;
    seen.add(normalized);
    output.push(normalized);
  }};
  const collect = (seen) => {{
    const urls = [];
    const push = (value) => {{
      const normalized = normalizeUrl(value);
      if (!normalized) return;
      if (!normalized.includes("/favlist")) return;
      if (!normalized.includes("ftype=collect")) return;
      if (!normalized.includes("ctype=21")) return;
      if (!normalized.includes("fid=")) return;
      if (seen.has(normalized)) return;
      urls.push(normalized);
    }};

    for (const node of Array.from(document.querySelectorAll("a[href]"))) {{
      push(node.href || "");
      push(node.getAttribute("href") || "");
    }}

    const html = document.documentElement?.outerHTML || "";
    const favlistMatches = html.match(/(?:https:\/\/space\.bilibili\.com)?\/\d+\/favlist\?[^"'<>\s]+/g) || [];
    for (const value of favlistMatches) {{
      push(value);
    }}

    const mid = resolveMid();
    const apiEntries = Array.from(performance.getEntriesByType?.("resource") || [])
      .map((entry) => entry.name || "")
      .filter((name) => typeof name === "string" && name);
    for (const name of apiEntries) {{
      const seasonMatch = name.match(/[?&]season_id=(\d+)/);
      if (seasonMatch && mid) {{
        push(`https://space.bilibili.com/${{mid}}/favlist?fid=${{seasonMatch[1]}}&ftype=collect&ctype=21`);
      }}
    }}

    push(location.href || "");
    return urls;
  }};
  const fetchCollectedUrlsViaApi = async () => {{
    const mid = resolveMid();
    if (!mid) return {{ urls: [], diagnostics: ["api:missing-mid"] }};
    const urls = [];
    const seen = new Set();
    const diagnostics = [];
    for (let page = 1; page <= 20; page += 1) {{
      const apiUrl = `https://api.bilibili.com/x/v3/fav/folder/collected/list?pn=${{page}}&ps=50&up_mid=${{mid}}&platform=web&web_location=333.1387`;
      try {{
        const response = await fetch(apiUrl, {{
          credentials: "include",
          headers: {{
            accept: "application/json, text/plain, */*"
          }}
        }});
        const text = await response.text();
        let payload = null;
        try {{
          payload = JSON.parse(text);
        }} catch (_error) {{
          diagnostics.push(`api-page:${{page}} status=${{response.status}} json-parse-failed`);
          break;
        }}
        const data = payload?.data;
        const list = Array.isArray(data?.list)
          ? data.list
          : Array.isArray(data?.items)
            ? data.items
            : [];
        diagnostics.push(`api-page:${{page}} status=${{response.status}} count=${{list.length}} code=${{payload?.code ?? "?"}}`);
        for (const item of list) {{
          const rawTargetUrl = item?.target_url || item?.url || item?.link || item?.jump_url || item?.view_url || "";
          if (rawTargetUrl) {{
            pushFavlistUrl(urls, seen, rawTargetUrl);
          }}
          const folderId = item?.id || item?.media_id || item?.fid || item?.season_id || item?.sid || "";
          if (folderId) {{
            pushFavlistUrl(
              urls,
              seen,
              `https://space.bilibili.com/${{mid}}/favlist?fid=${{folderId}}&ftype=collect&ctype=21`
            );
          }}
        }}
        const totalCount = Number(data?.count || data?.total || 0);
        const hasMore = typeof data?.has_more === "boolean"
          ? data.has_more
          : totalCount > page * 50 || list.length >= 50;
        if (!hasMore || list.length === 0) break;
        await sleep(250);
      }} catch (error) {{
        diagnostics.push(`api-page:${{page}} error=${{String(error)}}`);
        break;
      }}
    }}
    return {{ urls, diagnostics }};
  }};

  const collectApiCandidates = () => Array.from(performance.getEntriesByType?.("resource") || [])
    .map((entry) => entry.name || "")
    .filter((name) => typeof name === "string" && name)
    .filter((name) =>
      name.includes("/favlist") ||
      name.includes("ftype=collect") ||
      name.includes("ctype=21") ||
      name.includes("season/list") ||
      name.includes("season") ||
      name.includes("fav") ||
      name.includes("collect") ||
      name.includes("space")
    )
    .slice(0, 120);

  const findBestExactTextNode = (text) => {{
    const nodes = Array.from(document.querySelectorAll("*"))
      .filter((item) => normalizeText(item.textContent || "") === text);
    nodes.sort((left, right) => {{
      const leftSize = (left.outerHTML || "").length;
      const rightSize = (right.outerHTML || "").length;
      return leftSize - rightSize;
    }});
    return nodes[0] || null;
  }};
  const isValidFollowedCollectionText = (text) => {{
    if (!text) return false;
    if (text.length > 40) return false;
    if (!/[^\d]\s*\d+\s*$/.test(text)) return false;
    if (/^投稿\d*$/.test(text)) return false;
    if (/^收藏\d*$/.test(text)) return false;
    if (/^合集和系列\d*$/.test(text)) return false;
    if (/^关注数\d+/.test(text)) return false;
    if (/^粉丝数\d+/.test(text)) return false;
    if (/^视频\d+/.test(text)) return false;
    if (/^图文\d+/.test(text)) return false;
    if (/^音频\d+/.test(text)) return false;
    if (/^全部关注\s*\d+/.test(text)) return false;
    if (/^Ta的/.test(text) || /^TA的/.test(text)) return false;
    if (/^Wing_29/.test(text)) return false;
    return true;
  }};
  const findClickable = (node) => {{
    if (!node) return null;
    if (node.classList?.contains("fav-sidebar-item")) {{
      const inner = node.querySelector?.(".vui_sidebar-item");
      if (inner) return inner;
    }}
    const direct = node.closest?.("a,button,[role='button']") || null;
    if (direct) return direct;
    const listItem = node.closest?.("li") || null;
    if (listItem) return listItem;
    return node;
  }};
  const clickFirstByText = (matcher) => {{
    const node = Array.from(document.querySelectorAll("*"))
      .find((item) => matcher(normalizeText(item.textContent || "")));
    const clickable = findClickable(node);
    if (!clickable) return false;
    clickable.dispatchEvent(new MouseEvent("click", {{ bubbles: true, cancelable: true }}));
    if (typeof clickable.click === "function") {{
      clickable.click();
    }}
    return true;
  }};
  const describeNode = (node) => {{
    if (!node) return "";
    const text = normalizeText(node.textContent || "");
    const href = node.href || node.getAttribute?.("href") || "";
    const attrs = Array.from(node.attributes || [])
      .map((attr) => `${{attr.name}}=${{attr.value}}`)
      .join(" ");
    const html = (node.outerHTML || "").replace(/\s+/g, " ").slice(0, 240);
    return `text=${{text}} href=${{href}} attrs=${{attrs}} html=${{html}}`;
  }};
  const hasActiveState = (node) => {{
    if (!node) return false;
    const candidates = [node, node.querySelector?.(".vui_sidebar-item"), node.querySelector?.(".vui_sidebar-item-title")].filter(Boolean);
    return candidates.some((item) => {{
      const className = String(item.className || "");
      const ariaCurrent = String(item.getAttribute?.("aria-current") || "");
      return /active|current|selected/i.test(className) || ariaCurrent === "page" || ariaCurrent === "true";
    }});
  }};
  const snapshotClickState = (label, node, clickable) => {{
    const target = clickable || node;
    const targetText = normalizeText(target?.textContent || node?.textContent || "");
    const nodeClass = String(node?.className || "");
    const clickableClass = String(clickable?.className || "");
    const activeNodeText = normalizeText(document.querySelector(".fav-sidebar-item .vui_sidebar-item--active")?.textContent || "");
    const titleAttr = String(node?.getAttribute?.("title") || "");
    const ariaCurrent = String(target?.getAttribute?.("aria-current") || node?.getAttribute?.("aria-current") || "");
    const html = String(node?.outerHTML || "").replace(/\s+/g, " ").slice(0, 180);
    return `label=${{label}} text=${{targetText}} title=${{titleAttr}} href=${{location.href || ""}} nodeClass=${{nodeClass}} clickableClass=${{clickableClass}} active=${{hasActiveState(node)}} ariaCurrent=${{ariaCurrent}} activeNodeText=${{activeNodeText}} html=${{html}}`;
  }};
  const dispatchPointerSequence = (target) => {{
    if (!target) return;
    for (const eventName of ["pointerdown", "mousedown", "pointerup", "mouseup", "click"]) {{
      try {{
        target.dispatchEvent(new MouseEvent(eventName, {{ bubbles: true, cancelable: true, view: window }}));
      }} catch (_error) {{}}
    }}
    if (typeof target.click === "function") {{
      try {{
        target.click();
      }} catch (_error) {{}}
    }}
  }};
  const buildClickTargets = (node) => {{
    const targets = [];
    const push = (value) => {{
      if (!value) return;
      if (targets.includes(value)) return;
      targets.push(value);
    }};
    push(node?.querySelector?.(".vui_sidebar-item"));
    push(node?.querySelector?.(".vui_sidebar-item-title"));
    push(node);
    push(findClickable(node));
    return targets.filter(Boolean);
  }};
  const findScrollContainer = () => {{
    const roots = [
      document.querySelector(".fav-sidebar-item")?.parentElement,
      document.querySelector(".fav-sidebar-item")?.closest?.("[class*='scroll']"),
      followedRoot,
      document.scrollingElement,
    ].filter(Boolean);
    for (const node of roots) {{
      let current = node;
      while (current) {{
        if (current.scrollHeight > current.clientHeight + 20) {{
          return current;
        }}
        current = current.parentElement;
      }}
    }}
    return document.scrollingElement || document.documentElement || document.body;
  }};
  const collectVisibleFollowedNodes = () => {{
    const direct = Array.from(document.querySelectorAll(".fav-sidebar-item[title]"))
      .filter((node) => {{
        const text = normalizeText(node.textContent || "");
        return isValidFollowedCollectionText(text);
      }});
    if (direct.length > 0) return direct.slice(0, 60);
    return Array.from(document.querySelectorAll("*"))
      .map((node) => {{
        const text = normalizeText(node.textContent || "");
        if (!isValidFollowedCollectionText(text)) return null;
        return findBestExactTextNode(text);
      }})
      .filter(Boolean)
      .slice(0, 60);
  }};

  const allNodes = Array.from(document.querySelectorAll("*"));
  const sidebarCandidates = allNodes
    .map((node) => normalizeText(node.textContent || ""))
    .filter((text) => text && text.length <= 40)
    .filter((text) => isValidFollowedCollectionText(text))
    .slice(0, 40);

  const followedHeader = allNodes.find((node) => normalizeText(node.textContent || "").includes("TA追的合集/收藏夹"));
  const followedRoot = followedHeader?.parentElement?.parentElement || followedHeader?.parentElement || null;
  const candidateNodes = Array.from((followedRoot || document).querySelectorAll?.("*") || [])
    .filter((node) => {{
      const text = normalizeText(node.textContent || "");
      return text && text.length <= 40 && /^[^\d].*\d+\s*$/.test(text);
    }})
    .slice(0, 40);
  const clickedTitles = [];
  const clickDiagnostics = [];

  publishHint({{
    title: normalizeText(document.title || ""),
    url: location.href || "",
    urls: [],
    sidebarCandidates: Array.from(new Set(sidebarCandidates)),
    apiCandidates: collectApiCandidates(),
    sectionCandidates: ["stage:boot"],
    debugCandidates: [],
    clickDiagnostics: ["boot:script-started"]
  }});

  (async () => {{
    try {{
      clickFirstByText((text) => /^收藏\d*$/.test(text) || text === "收藏");
      await sleep(1200);
      clickFirstByText((text) => text.includes("TA追的合集/收藏夹"));
      await sleep(1200);

      const refreshedNodes = Array.from(document.querySelectorAll("*"));
      const refreshedSidebarCandidates = refreshedNodes
        .map((node) => normalizeText(node.textContent || ""))
        .filter((text) => text && text.length <= 40)
        .filter((text) => isValidFollowedCollectionText(text))
        .slice(0, 40);
      const seenUrls = new Set();
      let urls = collect(seenUrls);
      for (const url of urls) seenUrls.add(url);
      const apiFetchResult = await fetchCollectedUrlsViaApi();
      for (const url of apiFetchResult.urls) {{
        if (!seenUrls.has(url)) {{
          seenUrls.add(url);
          urls.push(url);
        }}
      }}
      const initialNodes = collectVisibleFollowedNodes();
      const debugCandidates = initialNodes
        .map((node) => describeNode(node))
        .filter((value) => value)
        .slice(0, 20);
      const scrollContainer = findScrollContainer();
      for (let round = 0; round < 12; round += 1) {{
        const clickableNodes = collectVisibleFollowedNodes();
        for (const node of clickableNodes) {{
          const targets = buildClickTargets(node);
          const text = normalizeText(targets[0]?.textContent || node.textContent || "");
          if (targets.length === 0 || !text) continue;
          if (clickedTitles.includes(text)) continue;
          clickedTitles.push(text);
          clickDiagnostics.push(snapshotClickState(`before:${{round}}:${{text}}`, node, targets[0]));
          let matched = false;
          for (let index = 0; index < targets.length; index += 1) {{
            const clickable = targets[index];
            dispatchPointerSequence(clickable);
            await sleep(500);
            const nextUrls = collect(seenUrls);
            for (const url of nextUrls) {{
              seenUrls.add(url);
              urls.push(url);
            }}
            const apiAfterClick = collectApiCandidates().slice(0, 10).join(" | ");
            const afterState = snapshotClickState(`after:${{round}}:${{text}}#${{index}}`, node, clickable);
            clickDiagnostics.push(`${{afterState}} api=${{apiAfterClick}}`);
            if (hasActiveState(node) || normalizeText(document.querySelector(".fav-sidebar-item .vui_sidebar-item--active")?.textContent || "") === text || nextUrls.length > 0) {{
              matched = true;
              break;
            }}
          }}
          if (!matched) {{
            clickDiagnostics.push(`unmatched:${{round}}:${{text}} href=${{location.href || ""}}`);
          }}
        }}
        const beforeTop = Number(scrollContainer?.scrollTop || 0);
        const step = Math.max(120, Math.floor(Number(scrollContainer?.clientHeight || 0) * 0.8));
        if (scrollContainer) {{
          scrollContainer.scrollTop = beforeTop + step;
        }}
        await sleep(700);
        const afterTop = Number(scrollContainer?.scrollTop || 0);
        clickDiagnostics.push(`scroll:${{round}} before=${{beforeTop}} after=${{afterTop}} step=${{step}}`);
        const nextUrls = collect(seenUrls);
        for (const url of nextUrls) {{
          seenUrls.add(url);
          urls.push(url);
        }}
        if (afterTop <= beforeTop) break;
      }}

      publishHint({{
        title: normalizeText(document.title || ""),
        url: location.href || "",
        urls: urls.slice(0, 100),
        sidebarCandidates: Array.from(new Set(refreshedSidebarCandidates)),
        apiCandidates: collectApiCandidates(),
        sectionCandidates: clickedTitles,
        debugCandidates,
        clickDiagnostics: clickDiagnostics.concat(apiFetchResult.diagnostics).slice(0, 120)
      }});
    }} catch (error) {{
      publishHint({{
        title: normalizeText(document.title || ""),
        url: location.href || "",
        urls: [],
        sidebarCandidates: Array.from(new Set(sidebarCandidates)),
        apiCandidates: collectApiCandidates(),
        sectionCandidates: clickedTitles.concat([`error:${{String(error)}}`]),
        debugCandidates: [],
        clickDiagnostics: clickDiagnostics.concat([`error:${{String(error)}}`]).slice(0, 80)
      }});
    }}
  }})();
}})();
"##,
        BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX, BILI_FOLLOWED_COLLECTION_WINDOW_HINT_PREFIX
    );

    let mut best_urls = Vec::<String>::new();
    let mut stable_rounds = 0usize;
    for _ in 0..40 {
        let _ = window.eval(&script);
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Some(hint) = parse_bilibili_followed_collection_hint_from_window(&window) {
            let mut resolved_urls = hint.urls.clone();
            if resolved_urls.is_empty() {
                resolved_urls = extract_bilibili_followed_root_favlist_candidates_from_api(
                    &request.url,
                    &hint.api_candidates,
                );
            }
            let mut changed = false;
            for url in resolved_urls {
                if !best_urls.iter().any(|item| item == &url) {
                    best_urls.push(url);
                    changed = true;
                }
            }
            stable_rounds = if changed {
                0
            } else {
                stable_rounds.saturating_add(1)
            };
            if !best_urls.is_empty() && stable_rounds >= 4 {
                let _ = window.close();
                return best_urls;
            }
        }
    }

    let urls = if !best_urls.is_empty() {
        best_urls
    } else {
        parse_bilibili_followed_collection_hint_from_window(&window)
            .map(|hint| {
                let mut resolved_urls = hint.urls.clone();
                if resolved_urls.is_empty() {
                    resolved_urls = extract_bilibili_followed_root_favlist_candidates_from_api(
                        &request.url,
                        &hint.api_candidates,
                    );
                }
                resolved_urls
            })
            .unwrap_or_default()
    };
    let _ = window.close();
    urls
}
