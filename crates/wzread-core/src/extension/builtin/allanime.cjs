const BASE = 'https://api.allanime.day/api';
function UA() {
  return 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36';
}
const MEDIA_BASE = 'https://allanimenews.com';
const SHOW_FIELDS =
  '_id name englishName nativeName thumbnail episodeCount score type status genres availableEpisodes season altNames countryOfOrigin';
const EP_FIELDS = '_id episodeIdNum thumbnails vidInforssub vidInforsdub vidInforsraw';

function escapeQuery(value) {
  return String(value || '').replace(/\\/g, '\\\\').replace(/"/g, '\\"');
}

function mediaUrl(path) {
  if (!path) return '';
  if (/^https?:\/\//i.test(path)) return path;
  return MEDIA_BASE + (path.startsWith('/') ? path : '/' + path);
}

function coverUrl(thumbnail) {
  if (!thumbnail) return '';
  if (/^https?:\/\//i.test(thumbnail)) return thumbnail;
  if (thumbnail.startsWith('//')) return 'https:' + thumbnail;
  return mediaUrl(thumbnail);
}

async function gql(query, userAgent) {
  const res = await fetch(BASE, {
    method: 'POST',
    headers: {
      'User-Agent': userAgent || UA(),
      'Content-Type': 'application/json',
      Accept: 'application/json',
      Origin: 'https://allmanga.to',
      Referer: 'https://allmanga.to/',
    },
    body: JSON.stringify({ query }),
    timeoutMs: 15000,
  });
  if (!res.ok) throw new Error('HTTP ' + res.status);
  const data = await res.json();
  if (data.errors && data.errors.length) {
    throw new Error(data.errors[0].message || 'GraphQL error');
  }
  return data.data || {};
}

function mapShow(show) {
  return {
    id: show._id,
    slug: show._id,
    title: show.englishName || show.name || show.nativeName || '',
    cover: coverUrl(show.thumbnail),
    kind: 'anime',
    type: 'anime',
  };
}

const SEARCH_QUERY = (query, sortBy, limit, page) =>
  '{shows(search:{sortBy:' +
  sortBy +
  (query ? ',query:"' + escapeQuery(query) + '"' : '') +
  '},limit:' +
  limit +
  ',page:' +
  page +
  '){edges{' +
  SHOW_FIELDS +
  '}}}';

async function searchShows(query, userAgent, sortBy, limit, page) {
  const data = await gql(SEARCH_QUERY(query, sortBy, limit, page), userAgent);
  const edges = (data.shows && data.shows.edges) || [];
  const items = edges.map(mapShow).filter((item) => item.id);
  return { data: items, total: items.length };
}

function decodeHex(value) {
  const out = [];
  for (let i = 0; i + 1 < value.length; i += 2) {
    out.push(parseInt(value.substr(i, 2), 16));
  }
  return out.map((code) => String.fromCharCode(code)).join('');
}

function decodeXor56(value) {
  if (!/^[0-9a-fA-F]+$/.test(value)) return value;
  const decrypted = decodeHex(value);
  let out = '';
  for (let i = 0; i < decrypted.length; i++) {
    out += String.fromCharCode(decrypted.charCodeAt(i) ^ 56);
  }
  const colon = out.lastIndexOf(':');
  return colon >= 0 ? out.slice(colon + 1) : out;
}

function decodeUrl(value) {
  if (!value) return value;
  if (value.startsWith('--') && /^[0-9a-fA-F]+$/.test(value.slice(2))) {
    return decodeXor56(value.slice(2));
  }
  return value;
}

function episodeNumber(info) {
  const num = Number(info.episodeIdNum);
  return isFinite(num) ? num : 0;
}

function mapEpisode(info) {
  const num = episodeNumber(info);
  return {
    id: String(num),
    slug: String(num),
    number: num,
    title: 'Episode ' + String(num),
  };
}

function addVariant(streams, kind, info, userAgent) {
  if (!info) return;
  const resolution =
    info.vidResolution !== undefined && info.vidResolution !== null
      ? String(info.vidResolution).replace(/[^0-9p]/gi, '')
      : '';
  const quality = resolution ? (resolution.endsWith('p') ? resolution : resolution + 'p') : 'auto';
  const headers = {
    'User-Agent': userAgent || UA(),
    Referer: MEDIA_BASE + '/',
    Origin: MEDIA_BASE,
  };
  const path = info.vidPath || info.vidSrc || info.src || '';
  const url = mediaUrl(decodeUrl(path));
  if (!url) return;
  const type = kind === 'Dub' ? 'dub' : kind === 'Raw' ? 'raw' : 'sub';
  streams.push({
    url,
    label: kind + ' ' + quality,
    type,
    format: 'mp4',
    quality,
    headers,
  });
}

function variants(value) {
  if (!value) return [];
  return Array.isArray(value) ? value : [value];
}

async function showsBySort(sortBy, userAgent, page) {
  const pageNum = Math.max(1, Number(page) || 1);
  const result = await searchShows('', userAgent, sortBy, 26, pageNum);
  return {
    data: result.data,
    total: result.total,
    page: pageNum,
    has_more: result.data.length >= 26,
  };
}

async function episodesForShow(showId, start, end, userAgent) {
  const query =
    '{episodeInfos(showId:"' +
    escapeQuery(showId) +
    '",episodeNumStart:' +
    start +
    ',episodeNumEnd:' +
    end +
    '){' +
    EP_FIELDS +
    '}}';
  const data = await gql(query, userAgent);
  return data.episodeInfos || [];
}

async function mangaInfo(bookId) {
  const query = '{show(_id:"' + escapeQuery(bookId) + '"){' + SHOW_FIELDS + '}}';
  const data = await gql(query, '');
  const show = data.show || {};
  const episodes = await episodesForShow(bookId, 0, 9999, '');
  const chapters = episodes
    .map(mapEpisode)
    .filter((chapter) => chapter.number > 0)
    .sort((a, b) => a.number - b.number);
  return {
    id: bookId,
    slug: bookId,
    title: show.englishName || show.name || '',
    cover: coverUrl(show.thumbnail),
    description: '',
    genres: show.genres || [],
    status: show.status || '',
    kind: 'anime',
    type: 'anime',
    chapters,
  };
}

async function episodeStreams(bookId, chapter, userAgent) {
  const num = Number(chapter) || 0;
  const episodes = await episodesForShow(bookId, num, num, userAgent);
  const episode = episodes.find((info) => episodeNumber(info) === num) || episodes[0];
  if (!episode) return { streams: [] };
  const streams = [];
  for (const entry of variants(episode.vidInforssub)) addVariant(streams, 'Sub', entry, userAgent);
  for (const entry of variants(episode.vidInforsdub)) addVariant(streams, 'Dub', entry, userAgent);
  for (const entry of variants(episode.vidInforsraw)) addVariant(streams, 'Raw', entry, userAgent);
  return { streams };
}

function streamItemsToJson(items) {
  const out = [];
  for (const item of items || []) {
    if (item && item.url) out.push(item);
  }
  return out;
}

const methods = {
  async search(query, userAgent) {
    return searchShows(String(query || ''), userAgent, 'Top', 26, 1);
  },
  async getPopular(userAgent, page) {
    return showsBySort('Trending', userAgent, page);
  },
  async getLatest(userAgent, page) {
    return showsBySort('Latest_Update', userAgent, page);
  },
  async manga_info(bookId) {
    return mangaInfo(String(bookId || ''));
  },
  async get_episode_streams(bookId, chapter, userAgent) {
    const result = await episodeStreams(String(bookId || ''), chapter, userAgent);
    return { streams: streamItemsToJson(result.streams) };
  },
  async getFilters() {
    return {};
  },
  async getSettings() {
    return {};
  },
};

async function call(method, params) {
  if (method === 'getFiltered') {
    const filter = params && params[0] ? params[0] : '{}';
    const userAgent = params && params[1];
    let parsed = {};
    try {
      parsed = typeof filter === 'string' ? JSON.parse(filter || '{}') : filter || {};
    } catch (err) {
      parsed = {};
    }
    const keyword =
      parsed.keyword || parsed.query || parsed.title || parsed.search || parsed.q || '';
    if (keyword) return searchShows(String(keyword), userAgent, 'Top', 26, 1);
    return showsBySort('Trending', userAgent, 1);
  }
  const fn = methods[method];
  if (!fn) throw new Error('Unsupported method: ' + method);
  return fn.apply(null, params || []);
}

module.exports = { name: 'AllAnime', call: call };