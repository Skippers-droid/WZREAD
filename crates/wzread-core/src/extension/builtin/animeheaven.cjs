'use strict';

const BASE = 'https://animeheaven.me';
const UA_FALLBACK =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36';
const DEFAULT_HEADERS = {
  Accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8',
  'Accept-Language': 'en-US,en;q=0.9',
};

let jar = new Map();

function captureCookies(response) {
  let raw = null;
  try {
    raw = response && response.headers ? response.headers.get('set-cookie') : null;
  } catch {
    raw = null;
  }
  if (!raw) return;
  for (const chunk of String(raw).split(',')) {
    const pair = chunk.split(';', 1)[0];
    if (!pair || pair.indexOf('=') <= 0) continue;
    const index = pair.indexOf('=');
    const name = pair.slice(0, index).trim();
    const value = pair.slice(index + 1).trim();
    if (name && !/^(expires|domain|path|max-age|secure|httponly|samesite)$/i.test(name)) jar.set(name, value);
  }
}

function cookieHeader(extra) {
  const pairs = [];
  for (const [name, value] of jar.entries()) pairs.push(name + '=' + value);
  if (extra) {
    for (const [name, value] of Object.entries(extra)) {
      const index = pairs.findIndex((item) => item.startsWith(name + '='));
      if (index >= 0) pairs[index] = name + '=' + value;
      else pairs.push(name + '=' + value);
    }
  }
  return pairs.join('; ');
}

function baseHeaders(userAgent, referer, extra) {
  const headers = { ...DEFAULT_HEADERS, ...(extra || {}) };
  headers['User-Agent'] = userAgent && String(userAgent).trim() ? String(userAgent) : UA_FALLBACK;
  if (referer) headers.Referer = referer;
  const cookie = cookieHeader();
  if (cookie) headers.Cookie = cookie;
  return headers;
}

async function fetchText(url, options) {
  const opts = options || {};
  const res = await fetch(url, {
    method: 'GET',
    headers: baseHeaders(opts.userAgent, opts.referer, opts.headers),
    timeoutMs: opts.timeoutMs || 20000,
  });
  captureCookies(res);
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
  if (!url) return '';
  try {
    return new URL(url, BASE).toString();
  } catch {
    return url;
  }
}

function attr(tag, name) {
  const match = tag.match(new RegExp(name + '\\s*=\\s*("([^"]*)"|\'([^\']*)\'|([^\\s>]+))', 'i'));
  if (!match) return '';
  return decodeEntities(match[2] !== undefined ? match[2] : match[3] !== undefined ? match[3] : match[4] || '');
}

function parseSearchItems(html) {
  const items = [];
  const seen = new Set();
  const anchorRe = /<a\b[^>]*href\s*=\s*["']?\/anime\.php\?([A-Za-z0-9]+)["']?[^>]*>([\s\S]*?)<\/a>/g;
  let match;
  while ((match = anchorRe.exec(html))) {
    const id = match[1];
    const block = match[2];
    if (seen.has(id)) continue;
    const nameMatch = block.match(/class\s*=\s*["']?fastname["']?[^>]*>([\s\S]*?)</);
    const imgMatch = block.match(/<img\b[^>]*>/);
    const title = nameMatch ? stripTags(nameMatch[1]) : imgMatch ? attr(imgMatch[0], 'alt') : '';
    if (!title) continue;
    seen.add(id);
    const cover = imgMatch ? absoluteUrl(attr(imgMatch[0], 'src')) : '';
    items.push({ id, slug: id, title, cover, kind: 'anime', type: 'anime' });
  }
  return items;
}

function parseChartItems(html) {
  const items = [];
  const seen = new Set();
  const blockRe = /<div class=['"]chart\b[^>]*>([\s\S]*?)(?=<div class=['"]chart\b|<\/body>)/g;
  let match;
  while ((match = blockRe.exec(html))) {
    const block = match[1];
    const linkMatch = block.match(/href\s*=\s*["']?\/?anime\.php\?([A-Za-z0-9]+)/);
    if (!linkMatch) continue;
    const id = linkMatch[1];
    if (seen.has(id)) continue;
    const titleMatch = block.match(/class=['"]?charttitle[^>]*>\s*<a\b[^>]*>([\s\S]*?)<\/a>/);
    const imgMatch = block.match(/<img\b[^>]*class=['"]?coverimg[^>]*>/);
    const title = titleMatch ? stripTags(titleMatch[1]) : imgMatch ? attr(imgMatch[0], 'alt') : '';
    if (!title) continue;
    seen.add(id);
    const cover = imgMatch ? absoluteUrl(attr(imgMatch[0], 'src')) : '';
    items.push({ id, slug: id, title, cover, kind: 'anime', type: 'anime' });
  }
  return items;
}

function parseEpisodes(html, bookId) {
  const episodes = [];
  const seen = new Set();
  const anchorRe = /<a\b[^>]*(?:onclick|onmouseover)\s*=\s*["'][^"']*gate[ah]\s*\(\s*["']([A-Za-z0-9]+)["'][^"']*["'][^>]*>([\s\S]*?)<\/a>/g;
  let match;
  while ((match = anchorRe.exec(html))) {
    const key = match[1];
    if (seen.has(key)) continue;
    const block = match[2];
    const numMatch =
      block.match(/class\s*=\s*["']?\s*watch2[^>]*>\s*([0-9]+(?:\.[0-9]+)?)\s*</) ||
      stripTags(block).match(/episode\s*([0-9]+(?:\.[0-9]+)?)/i);
    const rawNum = numMatch ? numMatch[1] : '';
    if (!rawNum) continue;
    seen.add(key);
    const number = Number(rawNum);
    episodes.push({
      id: key,
      slug: String(number),
      number,
      title: 'Episode ' + rawNum,
      bookId,
    });
  }
  episodes.sort((a, b) => a.number - b.number);
  return episodes;
}

async function search(query, userAgent) {
  const url = BASE + '/fastsearch.php?xhr=1&s=' + encodeURIComponent(String(query || '').trim());
  const html = await fetchText(url, { userAgent, referer: BASE + '/' });
  const items = parseSearchItems(html);
  return { data: items, total: items.length, page: 1, has_more: false };
}

async function listPage(path, userAgent, page) {
  const current = Number(page) || 1;
  if (current > 1) return { data: [], total: 0, page: current, has_more: false };
  const html = await fetchText(BASE + path, { userAgent, referer: BASE + '/' });
  const items = parseChartItems(html);
  return { data: items, total: items.length, page: 1, has_more: false };
}

function parseAnimeMeta(html) {
  const titleMatch = html.match(/class\s*=\s*["']?infotitle[^>]*>([\s\S]*?)<\/div>/);
  const title = titleMatch ? stripTags(titleMatch[1]) : '';
  const descMatch = html.match(/class\s*=\s*["']?infodes[^>]*>([\s\S]*?)<\/div>/);
  const description = descMatch ? stripTags(descMatch[1]) : '';
  const coverMatch = html.match(/<img\b[^>]*class\s*=\s*["']?posterimg[^>]*>/);
  const cover = coverMatch ? absoluteUrl(attr(coverMatch[0], 'src')) : '';
  const genres = [];
  const tagsMatch = html.match(/class\s*=\s*["']?infotags[^>]*>([\s\S]*?)<\/div>\s*<div/);
  const tagsHtml = tagsMatch ? tagsMatch[1] : '';
  const tagRe = /class\s*=\s*["']?boxitem[^>]*>([\s\S]*?)<\/div>/g;
  let tag;
  while ((tag = tagRe.exec(tagsHtml))) {
    const name = stripTags(tag[1]);
    if (name && !genres.includes(name)) genres.push(name);
  }
  const yearMatch = html.match(/class\s*=\s*["']?infoyear[^>]*>([\s\S]*?)<\/div>/);
  const yearHtml = yearMatch ? yearMatch[1] : '';
  const status = /\?/.test(yearHtml) ? 'ongoing' : yearHtml ? 'completed' : '';
  return { title, description, cover, genres, status };
}

async function mangaInfo(bookId, userAgent) {
  const id = String(bookId || '').split('::')[0].replace(/^anime\.php\?/, '');
  if (!id) return { id: '', slug: '', title: '', cover: '', description: '', genres: [], status: '', kind: 'anime', type: 'anime', chapters: [] };
  const html = await fetchText(BASE + '/anime.php?' + id, { userAgent, referer: BASE + '/' });
  const meta = parseAnimeMeta(html);
  return {
    id,
    slug: id,
    title: meta.title || id,
    cover: meta.cover,
    description: meta.description,
    genres: meta.genres,
    status: meta.status,
    kind: 'anime',
    type: 'anime',
    chapters: parseEpisodes(html, id),
  };
}

function stripComments(html) {
  return String(html).replace(/<!--[\s\S]*?-->/g, ' ');
}

function parseGateSources(html) {
  const body = stripComments(html);
  const sources = [];
  const seen = new Set();
  const sourceRe = /<source\b[^>]*>/g;
  let match;
  while ((match = sourceRe.exec(body))) {
    const src = absoluteUrl(attr(match[0], 'src'));
    if (!/^https?:\/\//i.test(src)) continue;
    if (/[?&]bot(?:$|[&?])/.test(src)) continue;
    if (seen.has(src)) continue;
    seen.add(src);
    sources.push(src);
  }
  return sources;
}

async function gateStreams(key, referer, userAgent) {
  const html = await fetchText(BASE + '/gate.php', {
    userAgent,
    referer,
    headers: { Origin: BASE, 'Cache-Control': 'no-cache' },
    timeoutMs: 20000,
  });
  const text = stripTags(html).toLowerCase();
  if (/watch\s+episode\s+on\s+animeheaven\.me/i.test(text)) return [];
  const sources = parseGateSources(html);
  if (!sources.length) return [];
  return sources.map((url, index) => ({
    url,
    label: index === 0 ? 'AnimeHeaven' : 'AnimeHeaven ' + (index + 1),
    type: 'sub',
    format: /\.m3u8(?:$|[?#])/i.test(url) ? 'hls' : 'mp4',
    quality: 'auto',
    headers: { Referer: BASE + '/' },
  }));
}

async function episodeStreams(bookId, chapterId, userAgent) {
  const id = String(bookId || '').split('::')[0].replace(/^anime\.php\?/, '');
  const chapter = String(chapterId || '');
  if (!id || !chapter) return { streams: [] };
  const referer = BASE + '/anime.php?' + id;
  let key = chapter;
  if (!/^[A-Za-z0-9]{16,64}$/.test(key) || /^\d+(\.\d+)?$/.test(key)) {
    const html = await fetchText(referer, { userAgent, referer: BASE + '/' });
    const episodes = parseEpisodes(html, id);
    const found =
      episodes.find((item) => item.id === chapter) ||
      episodes.find((item) => String(item.number) === chapter) ||
      episodes.find((item) => item.slug === chapter);
    if (!found) return { streams: [] };
    key = found.id;
  }
  let streams = [];
  for (let attempt = 0; attempt < 2 && !streams.length; attempt += 1) {
    try {
      streams = await gateStreams(key, referer, userAgent);
    } catch {
      streams = [];
    }
    if (!streams.length) await new Promise((resolve) => setTimeout(resolve, 1200));
  }
  return { streams };
}

module.exports = {
  name: 'AnimeHeaven',
  async call(method, params) {
    const list = Array.isArray(params) ? params : [];
    switch (method) {
      case 'search':
        return search(list[0], list[1]);
      case 'getPopular':
        return listPage('/popular.php', list[0], list[1]);
      case 'getLatest':
        return listPage('/new.php', list[0], list[1]);
      case 'manga_info':
        return mangaInfo(list[0], list[1]);
      case 'get_episode_streams':
        return episodeStreams(list[0], list[1], list[2]);
      default:
        return {};
    }
  },
};