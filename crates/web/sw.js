/* Service Worker：断网也要能打开（W093）。
 *
 * 为什么要有它：会场没网是既定场景。页面原来是纯静态 + 现场 fetch，断网刷新
 * 就是白屏——连「没网」这句话都得先加载 3.6MB wasm 才画得出来。所以缓存必须
 * 先于应用存在：壳、样式、数据在安装时进缓存，断网时由这里直接交付，再由
 * `platform/sw.rs` 把「离线 + 这是存档不是新数据」那句话显示出来。
 *
 * 三条口径：
 *   1. **缓存名带构建号**（`BUILD`，trunk post_build 把占位符换成产物哈希）。
 *      改动一次产物，缓存名就变，`activate` 里把旧前缀的整批删掉。名字不变
 *      的版本策略等于没有策略：用户会一直看着第一次打开的那份旧站点。
 *   2. **导航先网络、后缓存**，并且网络失败时给的页面里带 `data-assay-offline`
 *      标记。断网时读者看到的是一份「标了存档」的页面，不是白屏，也不是一份
 *      看着像新数据的旧页面。
 *   3. **静态资源先缓存**（样式 / wasm / 证据 / 报告），断网时照样能翻详情——
 *      会场上要讲的东西得事先点过一次，这是「已看过」的含义，别写成「全站离线」。
 *
 * 注册不在这里：注册逻辑在 Rust 侧（`platform/sw.rs`），失败只打日志、页面照开。
 */

'use strict';

// 构建号占位符，由 Trunk.toml 的 post_build 钩子替换成产物指纹。
const BUILD = '__ASSAY_BUILD__';
const CACHE_PREFIX = 'assay-';
const SHELL_CACHE = `${CACHE_PREFIX}shell-${BUILD}`;
const RUNTIME_CACHE = `${CACHE_PREFIX}runtime-${BUILD}`;

// 断网时页面上的标记属性（与 `platform/sw.rs::OFFLINE_ATTR` 逐字一致）。
const OFFLINE_ATTR = 'data-assay-offline';

// 导航的网络等待上限：会场 wifi 常见「连上了但不通」，TCP 会一直等。
// 超过这个时间就走缓存——宁可给存档，也不给一片白。
const NETWORK_TIMEOUT_MS = 2500;
// 网络通了但回的是非 2xx（网关 502 / 认证页 302 到登录）时，
// 前台页面比缓存里的旧壳更不可信，同样按失败处理。
const OK = (r) => r && r.ok;

// 壳的固定入口。其余资源从 index.html 里现读，避免在这里抄一份文件清单
// ——抄了就会漏，漏了在断网那一刻才发现。
const SHELL_SEEDS = ['./', './index.html', './style/main.css', './data.json', './favicon.svg', './og.png'];

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      await precache();
      // 新版本不等旧标签页关闭：会场现场没人会去关标签页，等下去就是永远不生效。
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const names = await caches.keys();
      await Promise.all(
        names
          .filter((n) => n.startsWith(CACHE_PREFIX) && n !== SHELL_CACHE && n !== RUNTIME_CACHE)
          .map((n) => caches.delete(n)),
      );
      await self.clients.claim();
    })(),
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;

  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  // 探针路径（`/__offline` 这类）一律直连网络：自测要能确定地打到服务器。
  if (url.pathname.includes('/__')) return;

  if (req.mode === 'navigate' || req.destination === 'document') {
    event.respondWith(navigate(req));
    return;
  }
  event.respondWith(asset(req));
});

/** 导航：网络优先，失败给带离线标记的缓存壳。 */
async function navigate(req) {
  try {
    const res = await withTimeout(fetch(req), NETWORK_TIMEOUT_MS);
    if (!OK(res)) throw new Error(`HTTP ${res.status}`);
    const copy = res.clone();
    (await caches.open(SHELL_CACHE)).put('./index.html', copy);
    notify('assay-online');
    return res;
  } catch (err) {
    const cached = await caches.match('./index.html', { ignoreSearch: true });
    if (!cached) throw err;
    notify('assay-offline');
    return offlineDocument(cached);
  }
}

/** 把缓存里的壳标成「存档」，页面脚本据此立刻显示离线状态。 */
async function offlineDocument(cached) {
  const html = await cached.text();
  // 已经有标记就别叠第二遍（同一份缓存可能被多次取出）。
  const marked = html.includes(OFFLINE_ATTR)
    ? html
    : html.replace('<html ', `<html ${OFFLINE_ATTR}="1" `);
  return new Response(marked, {
    status: 200,
    headers: {
      'Content-Type': 'text/html; charset=utf-8',
      'X-Assay-Offline': '1',
    },
  });
}

/** 静态资源：缓存优先，未命中再走网络并留档。 */
async function asset(req) {
  const hit = await caches.match(req, { ignoreSearch: true });
  if (hit) return hit;
  try {
    const res = await fetch(req);
    if (OK(res)) {
      const copy = res.clone();
      (await caches.open(RUNTIME_CACHE)).put(req, copy);
      notify('assay-online');
    }
    return res;
  } catch (err) {
    const shell = await caches.match('./index.html', { ignoreSearch: true });
    if (!shell) throw err;
    return shell;
  }
}

/** 预缓存：壳 + 壳里引用的同源资源 + 样式递归引用的子表。 */
async function precache() {
  const cache = await caches.open(SHELL_CACHE);
  const seen = new Set();
  const queue = [...SHELL_SEEDS];

  while (queue.length) {
    const raw = queue.shift();
    const abs = new URL(raw, self.registration.scope).href;
    if (seen.has(abs)) continue;
    seen.add(abs);

    const text = await cacheOne(cache, abs);
    // 样式里的 @import 必须跟着抓：主表抓到了、子表没抓到，断网时页面无样式，
    // 而所有按类名查 DOM 的断言照样全过（那种坏最难发现）。
    if (abs.endsWith('.css') && text) queue.push(...imports(text, abs));
    if (abs.endsWith('index.html') || abs.endsWith('/')) queue.push(...sameOriginRefs(text, abs));
  }
}

/** 抓一个文件进缓存并返回文本（非文本返回空串）。失败不连坐。 */
async function cacheOne(cache, abs) {
  try {
    // cache: 'reload' 绕开 HTTP 缓存：装进来的必须是这次构建的字节，
    // 否则会拿上一版的 css/wasm 配上这一版的 index.html（SRI 对不上，整份表被拒载）。
    const res = await fetch(new Request(abs, { cache: 'reload', credentials: 'same-origin' }));
    if (!OK(res)) return '';
    const isText = /\.(css|html|js|json)$/.test(abs) || abs.endsWith('/');
    const text = isText ? await res.clone().text() : '';
    await cache.put(abs, res);
    return text;
  } catch {
    return '';
  }
}

/** index.html 里的同源 src/href。 */
function sameOriginRefs(html, base) {
  const out = [];
  for (const m of (html || '').matchAll(/(?:src|href)="([^"]+)"/g)) {
    out.push(...resolve(m[1], base));
  }
  return out;
}

/** css 里的 @import 目标。 */
function imports(css, base) {
  const out = [];
  for (const m of (css || '').matchAll(/@import\s+(?:url\()?["']?([^"')\s;]+)/g)) {
    out.push(...resolve(m[1], base));
  }
  return out;
}

function resolve(ref, base) {
  try {
    const u = new URL(ref, base);
    if (u.origin !== self.location.origin) return []; // 外链字体将来接进来也不会把安装拖死
    return [u.href];
  } catch {
    return [];
  }
}

/** 给已打开的页面发一条纯字符串消息（Rust 侧按字符串取，不解析 JSON）。 */
async function notify(kind) {
  const clients = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
  for (const c of clients) c.postMessage(kind);
}

function withTimeout(promise, ms) {
  return Promise.race([
    promise,
    new Promise((_, reject) => setTimeout(() => reject(new Error('network timeout')), ms)),
  ]);
}
