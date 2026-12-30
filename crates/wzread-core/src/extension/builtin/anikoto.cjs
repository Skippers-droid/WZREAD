'use strict';

const BASE = 'https://anikoto.net';
const UA_FALLBACK =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36';
const DEFAULT_HEADERS = {
  Accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8',
  'Accept-Language': 'en-US,en;q=0.9',
  Referer: BASE + '/',
};

const MEGACLOUD_KEYS_URL = 'https://raw.githubusercontent.com/yogesh-hacker/MegacloudKeys/refs/heads/main/keys.json';
const MEGACLOUD_DECRYPT_API = 'https://megacloud-api-nine.vercel.app/';
const MEGAPLAY_PLAYLIST_HOSTS = ['megaplay.buzz', 'vidwish.live', 'vidtube.site', 'megacloud.bloggy.click'];
const MEGACLOUD_HOST = 'megacloud.blog';
const MEGAPLAY_STANDARD_HOST = /(?:megaplay\.buzz|vidwish\.live|vidtube\.site|megacloud\.bloggy\.click|megacloud\.blog)$/;

function baseHeaders(userAgent, referer) {
  const headers = { ...DEFAULT_HEADERS, Referer: referer || BASE + '/' };
  if (userAgent) headers['User-Agent'] = userAgent;
  else headers['User-Agent'] = UA_FALLBACK;
  return headers;
}

async function fetchText(url, options) {
  const opts = options || {};
  const headers = baseHeaders(opts.userAgent, opts.referer);
  if (opts.ajax) {
    headers['X-Requested-With'] = 'XMLHttpRequest';
    headers.Accept = 'application/json, text/javascript, */*; q=0.01';
  }
  const res = await fetch(url, {
    headers,
    timeoutMs: opts.timeoutMs || 15000,
  });
  if (!res.ok) throw new Error('HTTP ' + res.status + ' for ' + url);
  return res.text();
}

function decodeEntities(text) {
  return String(text)
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#039;/g, "'")
    .replace(/&#x27;/g, "'")
    .replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n)));
}

function stripTags(html) {
  return decodeEntities(String(html).replace(/<[^>]*>/g, ' ')).replace(/\s+/g, ' ').trim();
}

function absoluteUrl(url) {
  try {
    return new URL(url, BASE).toString();
  } catch {
    return url;
  }
}

function parseSearchItems(html) {
  const items = [];
  const seen = new Set();
  const anchorRe = /class="name d-title"[^>]*href="([^"]+)"[^>]*>([\s\S]*?)<\/a>/g;
  let match;
  while ((match = anchorRe.exec(html))) {
    const href = match[1];
    const slugMatch = href.match(/\/watch\/([^\/?#]+)/);
    if (!slugMatch) continue;
    const slug = slugMatch[1];
    if (seen.has(slug)) continue;
    seen.add(slug);
    const title = stripTags(match[2]);
    if (!title) continue;
    const head = html.lastIndexOf('img', match.index);
    let cover = '';
    if (head !== -1) {
      const imgMatch = html.slice(Math.max(0, head - 200), head + 200).match(/<img[^>]*src="([^"]+)"/);
      if (imgMatch) cover = absoluteUrl(imgMatch[1]);
    }
    items.push({ id: slug, slug, title, cover, kind: 'anime', type: 'anime' });
  }
  return items;
}

async function loadFilterPage(path, userAgent) {
  const html = await fetchText(BASE + path, {
    userAgent,
    referer: BASE + '/',
  });
  return parseSearchItems(html);
}

async function popular(page, userAgent) {
  const items = await loadFilterPage('/filter?order=popular&page=' + page, userAgent);
  return { data: items, total: items.length, page, has_more: items.length > 0 };
}

async function latest(page, userAgent) {
  const items = await loadFilterPage('/filter?order=update&page=' + page, userAgent);
  return { data: items, total: items.length, page, has_more: items.length > 0 };
}

async function search(query, userAgent) {
  const items = await loadFilterPage('/filter?keyword=' + encodeURIComponent(query), userAgent);
  return { data: items, total: items.length, page: 1, has_more: false };
}

async function watchInfo(slug, userAgent) {
  const html = await fetchText(BASE + '/watch/' + slug, {
    userAgent,
    referer: BASE + '/',
  });
  const idMatch = html.match(/id="watch-main"[^>]*data-id="([^"]+)"/);
  const animeId = idMatch ? idMatch[1] : '';
  let episodesHtml = '';
  const episodesDiv = html.match(/<div id="w-episodes"[^>]*>([\s\S]*?)<\/div>/);
  if (episodesDiv) episodesHtml = episodesDiv[1];
  if (!episodesHtml && animeId) {
    const ajax = await fetchText(BASE + '/ajax/episode/list/' + animeId, {
      userAgent,
      referer: BASE + '/watch/' + slug,
      ajax: true,
    });
    try {
      episodesHtml = JSON.parse(ajax).result || '';
    } catch {
      episodesHtml = ajax;
    }
  }
  const episodes = [];
  const epRe = /<a[^>]*data-num="([^"]+)"[^>]*data-ids="([^"]+)"[^>]*>([\s\S]*?)<\/a>/g;
  let epMatch;
  while ((epMatch = epRe.exec(episodesHtml))) {
    const number = Number(epMatch[1]);
    if (!Number.isFinite(number)) continue;
    const dataIds = epMatch[2];
    const titleMatch = epMatch[3].match(/title="([^"]+)"/);
    const episodeTitle = titleMatch ? decodeEntities(titleMatch[1]) : 'Episode ' + epMatch[1];
    episodes.push({
      id: slug + '::' + epMatch[1] + '::' + dataIds,
      number,
      title: episodeTitle,
      slug: String(number),
      url: BASE + '/watch/' + slug + '/ep-' + epMatch[1],
    });
  }
  return { animeId, episodes };
}

async function mangaInfo(book, userAgent) {
  const slug = String(book || '').split('::')[0];
  if (!slug) return { id: book, title: '', chapters: [] };
  const html = await fetchText(BASE + '/watch/' + slug, {
    userAgent,
    referer: BASE + '/',
  });
  const idMatch = html.match(/id="watch-main"[^>]*data-id="([^"]+)"/);
  const animeId = idMatch ? idMatch[1] : '';
  const titleMatch = html.match(/class="title d-title"[^>]*data-jp="([^"]*)"[^>]*>([\s\S]*?)<\/h1>/);
  const title = titleMatch ? stripTags(titleMatch[2]) : slug;
  const coverMatch = html.match(/class="poster"[^>]*>[\s\S]*?<img[^>]*src="([^"]+)"/);
  const cover = coverMatch ? absoluteUrl(coverMatch[1]) : '';
  const descMatch = html.match(/class="synopsis"[^>]*>[\s\S]*?<div class="content"[^>]*>([\s\S]*?)<\/div>/);
  const description = descMatch ? stripTags(descMatch[1]) : '';
  const genres = [];
  const genreRe = /class="genre"[^>]*>[\s\S]*?<\/div>/g;
  let genreMatch;
  while ((genreMatch = genreRe.exec(html))) {
    const linkRe = /<a[^>]*>([^<]+)<\/a>/g;
    let tag;
    while ((tag = linkRe.exec(genreMatch[0]))) {
      const name = tag[1].trim();
      if (name && !genres.includes(name)) genres.push(name);
    }
  }
  const { episodes } = await loadEpisodes(slug, animeId, userAgent);
  return {
    id: slug,
    slug,
    title,
    description,
    cover,
    kind: 'anime',
    type: 'anime',
    chapters: episodes,
  };
}

async function loadEpisodes(slug, animeId, userAgent) {
  if (animeId) {
    const ajax = await fetchText(BASE + '/ajax/episode/list/' + animeId, {
      userAgent,
      referer: BASE + '/watch/' + slug,
      ajax: true,
    });
    let html = '';
    try {
      html = JSON.parse(ajax).result || '';
    } catch {
      html = ajax;
    }
    if (html) return { episodes: parseEpisodes(slug, html) };
  }
  const html = await fetchText(BASE + '/watch/' + slug, {
    userAgent,
    referer: BASE + '/',
  });
  return { episodes: parseEpisodes(slug, html) };
}

function parseEpisodes(slug, html) {
  const episodes = [];
  const seen = new Set();
  const epRe = /<a[^>]*data-num="([^"]+)"[^>]*data-ids="([^"]+)"[^>]*>([\s\S]*?)<\/a>/g;
  let match;
  while ((match = epRe.exec(html))) {
    const number = Number(match[1]);
    if (!Number.isFinite(number) || seen.has(number)) continue;
    seen.add(number);
    const dataIds = match[2];
    const titleMatch = match[3].match(/title="([^"]+)"/);
    const title = titleMatch ? decodeEntities(titleMatch[1]) : 'Episode ' + match[1];
    episodes.push({
      id: slug + '::' + match[1] + '::' + dataIds,
      number,
      title,
      slug: String(number),
      url: BASE + '/watch/' + slug + '/ep-' + match[1],
    });
  }
  episodes.sort((a, b) => a.number - b.number);
  return episodes;
}

async function serversForEpisode(slug, number, dataIds, userAgent) {
  const epReferer = BASE + '/watch/' + slug + '/ep-' + number;
  const raw = await fetchText(BASE + '/ajax/server/list?servers=' + encodeURIComponent(dataIds), {
    userAgent,
    referer: epReferer,
    ajax: true,
  });
  let html = raw;
  try {
    html = JSON.parse(raw).result || '';
  } catch {
    // fragment already
  }
  const servers = [];
  const typeRe = /<div class="type" data-type="([^"]+)">([\s\S]*?)<\/ul>/g;
  let typeMatch;
  while ((typeMatch = typeRe.exec(html))) {
    const type = (typeMatch[1] || 'sub').toLowerCase();
    const liRe = /<li[^>]*data-sv-id="([^"]+)"[^>]*data-link-id="([^"]+)"[^>]*>([\s\S]*?)<\/li>/g;
    let li;
    while ((li = liRe.exec(typeMatch[2]))) {
      const name = stripTags(li[3]) || 'Server';
      servers.push({
        name,
        type,
        svId: li[1],
        linkId: li[2],
        id: [slug, number, name, li[2], li[1]].join('::'),
      });
    }
  }
  return servers;
}

function decodeScriptString(value) {
  return value.replace(/\\u([\dA-Fa-f]{4})|\\x([\dA-Fa-f]{2})|\\([\\'"bnfrtv0])/g, (_, unicode, hex, escaped) => {
    if (unicode) return String.fromCharCode(parseInt(unicode, 16));
    if (hex) return String.fromCharCode(parseInt(hex, 16));
    const map = { b: '\b', n: '\n', f: '\f', r: '\r', t: '\t', v: '\v', 0: '\0' };
    return map[escaped] ?? escaped;
  });
}

function getScriptStrings(script) {
  const strings = [];
  let index = 0;
  let previous = '';
  while (index < script.length) {
    const char = script[index];
    if (char === '/' && script[index + 1] === '/') {
      index = script.indexOf('\n', index + 2);
      if (index < 0) break;
      continue;
    }
    if (char === '/' && script[index + 1] === '*') {
      index = script.indexOf('*/', index + 2);
      if (index < 0) break;
      index += 2;
      continue;
    }
    if (char === '/' && /[=(:,[!&|?{};]/.test(previous)) {
      index++;
      let inClass = false;
      while (index < script.length) {
        if (script[index] === '\\') {
          index += 2;
          continue;
        }
        if (script[index] === '[') inClass = true;
        if (script[index] === ']') inClass = false;
        if (script[index] === '/' && !inClass) {
          index++;
          while (/[a-z]/i.test(script[index] || '')) index++;
          break;
        }
        index++;
      }
      continue;
    }
    if (char === "'" || char === '"') {
      const quote = char;
      let value = '';
      index++;
      while (index < script.length && script[index] !== quote) {
        if (script[index] === '\\' && index + 1 < script.length) value += script[index++];
        value += script[index++];
      }
      strings.push(decodeScriptString(value));
      index++;
      continue;
    }
    if (char === '`') {
      index++;
      while (index < script.length && script[index] !== '`') index += script[index] === '\\' ? 2 : 1;
      index++;
      continue;
    }
    if (!/\s/.test(char)) previous = char;
    index++;
  }
  return Array.from(new Set(strings));
}

function base64UrlToBytes(value) {
  const padded = value.replace(/-/g, '+').replace(/_/g, '/');
  const normalized = padded + '='.repeat((4 - (padded.length % 4)) % 4);
  const binary = atob(normalized);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index);
  return bytes;
}

async function decryptMegaPlaySource(enc, script) {
  if (!enc || !script) return null;
  const encrypted = base64UrlToBytes(enc);
  if (!encrypted.length || encrypted.length % 16) return null;
  const subtle = globalThis.crypto && globalThis.crypto.subtle;
  if (!subtle) return null;
  const values = getScriptStrings(script).filter((item) => item.length > 0 && item.length <= 32);
  const ivs = values.filter((item) => item.length === 16);
  for (const keyValue of values) {
    const key = new Uint8Array(32);
    const raw = new TextEncoder().encode(keyValue);
    key.set(raw.subarray(0, Math.min(raw.length, 32)));
    let cryptoKey;
    try {
      cryptoKey = await subtle.importKey('raw', key, { name: 'AES-CBC' }, false, ['decrypt']);
    } catch {
      continue;
    }
    for (const ivValue of ivs) {
      const iv = new Uint8Array(16);
      const rawIv = new TextEncoder().encode(ivValue);
      iv.set(rawIv.subarray(0, Math.min(rawIv.length, 16)));
      try {
        const decrypted = await subtle.decrypt({ name: 'AES-CBC', iv }, cryptoKey, encrypted);
        const text = new TextDecoder().decode(decrypted);
        const parsed = JSON.parse(text);
        const source = parsed.file || parsed.url || parsed.sources?.file || parsed.sources?.[0]?.file;
        if (typeof source === 'string' && source) return source;
      } catch {
        // wrong key/iv guess
      }
    }
  }
  return null;
}

async function getMegacloudKeys() {
  const res = await fetch(MEGACLOUD_KEYS_URL, { timeoutMs: 8000 });
  if (!res.ok) throw new Error('HTTP ' + res.status);
  return res.json();
}

function playablePlaylistUrl(value) {
  if (!value) return null;
  try {
    const url = new URL(value);
    if (!url.pathname || url.pathname === '/') return null;
    return value;
  } catch {
    return null;
  }
}

async function resolveMegaplay(embedUrl, userAgent, serverName) {
  const host = new URL(embedUrl).host;
  const origin = 'https://' + host + '/';
  const html = await fetchText(embedUrl, { userAgent, referer: origin });
  const titleMatch = html.match(/<title>File ([0-9]+)/);
  if (!titleMatch) return null;
  const id = titleMatch[1];
  const res = await fetch('https://' + host + '/stream/getSources?id=' + id, {
    headers: {
      ...baseHeaders(userAgent, origin),
      'X-Requested-With': 'XMLHttpRequest',
      Accept: '*/*',
    },
    timeoutMs: 15000,
  });
  if (!res.ok) return null;
  const data = await res.json();
  let m3u8 = data.sources && data.sources.file;
  if (!m3u8 && data.enc) {
    const scripts = [];
    const scriptRe = /<script[^>]+src=["']([^"']+)["']/gi;
    let scriptMatch;
    while ((scriptMatch = scriptRe.exec(html))) {
      try {
        const url = new URL(scriptMatch[1], origin);
        if (url.host === host) scripts.push(url.href);
      } catch {
        // skip
      }
    }
    const contents = await Promise.all(
      scripts.map((url) =>
        fetch(url, { headers: baseHeaders(userAgent, origin), timeoutMs: 10000 })
          .then((response) => response.text())
          .catch(() => null),
      ),
    );
    const decryptScript =
      contents.find((value) => typeof value === 'string' && /getSources/i.test(value) && /AES-CBC/i.test(value)) || null;
    const decrypted = await decryptMegaPlaySource(data.enc, decryptScript);
    if (decrypted) m3u8 = decrypted;
  }
  m3u8 = playablePlaylistUrl(m3u8);
  if (!m3u8) return null;
  const subtitles = [];
  return {
    url: m3u8,
    referer: origin,
    serverName: serverName || 'Megaplay',
    type: 'hls',
    format: 'hls',
    subtitles,
    intro: data.intro || null,
    outro: data.outro || null,
  };
}

async function resolveMegacloud(embedUrl, userAgent, serverName) {
  const origin = new URL(embedUrl).origin + '/';
  const html = await fetchText(embedUrl, { userAgent, referer: origin });
  const nonceMatch =
    html.match(/\b[a-zA-Z0-9]{48}\b/) ||
    html.match(/\b([a-zA-Z0-9]{16})\b.*?\b([a-zA-Z0-9]{16})\b.*?\b([a-zA-Z0-9]{16})\b/);
  if (!nonceMatch) return null;
  const nonce = nonceMatch[0];
  const idPart = embedUrl.split('/e-1/')[1];
  const sId = idPart ? idPart.split('?')[0] : embedUrl.split('/').pop().split('?')[0];
  const res = await fetch('https://' + new URL(embedUrl).host + '/embed-2/v3/e-1/getSources?id=' + sId + '&_k=' + encodeURIComponent(nonce), {
    headers: {
      ...baseHeaders(userAgent, origin),
      'X-Requested-With': 'XMLHttpRequest',
      Accept: '*/*',
    },
    timeoutMs: 15000,
  });
  if (!res.ok) return null;
  const data = await res.json();
  let m3u8 = null;
  if (!data.encrypted || (data.sources && data.sources[0] && data.sources[0].file && data.sources[0].file.includes('.m3u8'))) {
    m3u8 = data.sources && data.sources[0] ? data.sources[0].file : null;
  } else {
    try {
      const keys = await getMegacloudKeys();
      const secret = keys.mega;
      if (secret) {
        const decryptUrl =
          MEGACLOUD_DECRYPT_API +
          '?encrypted_data=' + encodeURIComponent(data.sources[0].file) +
          '&nonce=' + encodeURIComponent(nonce) +
          '&secret=' + encodeURIComponent(secret);
        const decryptRes = await fetch(decryptUrl, { timeoutMs: 10000 });
        if (decryptRes.ok) {
          const decrypted = await decryptRes.text();
          const match = decrypted.match(/"file":"(.*?)"/);
          if (match) m3u8 = match[1];
        }
      }
    } catch {
      // ignore decrypt failure
    }
  }
  m3u8 = playablePlaylistUrl(m3u8);
  if (!m3u8) return null;
  return {
    url: m3u8,
    referer: origin,
    serverName: serverName || 'Megacloud',
    type: 'hls',
    format: 'hls',
    subtitles: [],
    intro: data.intro || null,
    outro: data.outro || null,
  };
}

async function resolveVidstream(embedUrl, userAgent, referer) {
  const html = await fetchText(embedUrl, { userAgent, referer });
  const epIdMatch = html.match(/data-ep-id=["'](\d+)["']/);
  const typeMatch = html.match(/type:\s*'(\w+)'/);
  const domain2Match = html.match(/domain2_url:\s*'([^']+)'/);
  if (!epIdMatch || !typeMatch || !domain2Match) return null;
  const saveDataUrl = domain2Match[1] + '/save_data.php?id=' + epIdMatch[1] + '-' + typeMatch[1];
  const res = await fetch(saveDataUrl, {
    headers: baseHeaders(userAgent, referer),
    timeoutMs: 10000,
  });
  if (!res.ok) return null;
  const data = await res.json();
  const sources = (data.data && data.data.sources) || [];
  const m3u8 = sources.length ? sources[0].url : null;
  if (!m3u8) return null;
  return {
    url: m3u8,
    referer: domain2Match[1] + '/',
    serverName: 'Vidstream',
    type: 'hls',
    format: 'hls',
    subtitles: [],
    intro: data.data ? data.data.intro : null,
    outro: data.data ? data.data.outro : null,
  };
}

async function resolveAnikotoEmbed(embedUrl, userAgent, serverName) {
  let hostname = '';
  try {
    hostname = new URL(embedUrl).hostname;
  } catch {
    return null;
  }
  const lower = hostname.toLowerCase();
  if (MEGAPLAY_PLAYLIST_HOSTS.some((host) => lower.includes(host))) {
    return resolveMegaplay(embedUrl, userAgent, serverName);
  }
  if (lower.includes(MEGACLOUD_HOST)) {
    return resolveMegacloud(embedUrl, userAgent, serverName);
  }
  let currentUrl = embedUrl;
  for (let index = 0; index < 2; index += 1) {
    const origin = (() => {
      try {
        return new URL(currentUrl).origin + '/';
      } catch {
        return BASE + '/';
      }
    })();
    let html;
    try {
      html = await fetchText(currentUrl, { userAgent, referer: origin });
    } catch {
      return null;
    }
    const iframeMatch = html.match(/<iframe[^>]+src=["']([^"']+)["']/i);
    if (iframeMatch) {
      try {
        const resolved = new URL(iframeMatch[1], currentUrl).toString();
        if (resolved !== currentUrl) {
          currentUrl = resolved;
          continue;
        }
      } catch {
        // fall through
      }
    }
    let finalHost = '';
    try {
      finalHost = new URL(currentUrl).hostname.toLowerCase();
    } catch {
      return null;
    }
    if (MEGAPLAY_PLAYLIST_HOSTS.some((host) => finalHost.includes(host))) {
      return resolveMegaplay(currentUrl, userAgent, serverName);
    }
    if (finalHost.includes(MEGACLOUD_HOST)) {
      return resolveMegacloud(currentUrl, userAgent, serverName);
    }
    return null;
  }
  return null;
}

async function episodeStreams(book, chapter, userAgent) {
  const rawChapter = String(chapter || '');
  let slug = '';
  let number = '';
  let dataIds = '';
  if (rawChapter.includes('::')) {
    [slug, number, dataIds] = rawChapter.split('::');
  } else {
    const bookSlug = String(book || '').split('::')[0];
    const info = await mangaInfo(bookSlug, userAgent).catch(() => null);
    const chapters = info && Array.isArray(info.chapters) ? info.chapters : [];
    const wanted = Number(rawChapter.replace(/[^0-9.]/g, ''));
    const found =
      chapters.find((item) => String(item.slug) === rawChapter || String(item.number) === rawChapter) ||
      (Number.isFinite(wanted) ? chapters.find((item) => Number(item.number) === wanted) : null) ||
      (Number.isFinite(wanted) && wanted >= 1 ? chapters[wanted - 1] : null);
    if (found) [slug, number, dataIds] = String(found.id || '').split('::');
  }
  if (!slug || !number) return { streams: [] };
  const epReferer = BASE + '/watch/' + slug + '/ep-' + number;
  const servers = await serversForEpisode(slug, number, dataIds || '', userAgent);
  const streams = [];
  for (const server of servers.slice(0, 4)) {
    try {
      const raw = await fetchText(
        BASE + '/ajax/server?get=' + encodeURIComponent(server.linkId) + '&sv=' + encodeURIComponent(server.svId),
        { userAgent, referer: epReferer, ajax: true },
      );
      let embedUrl = '';
      try {
        embedUrl = JSON.parse(raw).result.url || '';
      } catch {
        const match = raw.match(/"url":"(https?:[^"]+)"/);
        embedUrl = match ? match[1] : '';
      }
      if (!embedUrl) continue;
      let result = null;
      const lowerName = server.name.toLowerCase();
      if ((lowerName.includes('vidstream') || lowerName.includes('vidplay') || lowerName.includes('vid-')) &&
          !MEGAPLAY_STANDARD_HOST.test(new URL(embedUrl).hostname)) {
        result = await resolveVidstream(embedUrl, userAgent, epReferer).catch(() => null);
      }
      if (!result) {
        result = await resolveAnikotoEmbed(embedUrl, userAgent, server.name).catch(() => null);
      }
      if (!result || !playablePlaylistUrl(result.url)) continue;
      streams.push({
        url: result.url,
        label: server.name + (server.type && server.type !== 'sub' ? ' (' + server.type.toUpperCase() + ')' : ''),
        type: server.type === 'dub' ? 'dub' : 'sub',
        format: 'hls',
        quality: 'auto',
        headers: { Referer: result.referer || epReferer },
      });
    } catch {
      // skip failing server
    }
  }
  return { streams };
}

module.exports = {
  name: 'Anikoto',
  async call(method, params) {
    const [query, userAgent, page] = params;
    const ua = userAgent && String(userAgent).trim() ? String(userAgent) : UA_FALLBACK;
    switch (method) {
      case 'search':
        return search(query, ua);
      case 'getPopular':
        return popular(Number(page) || 1, ua);
      case 'getLatest':
        return latest(Number(page) || 1, ua);
      case 'manga_info':
        return mangaInfo(query, ua);
      case 'get_episode_streams':
        return episodeStreams(query, params[1], ua);
      default:
        return {};
    }
  },
};