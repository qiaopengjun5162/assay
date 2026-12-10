/**
 * 数验 Assay · 实时取数代理（Cloudflare Workers）。
 *
 * ## 它只做三件事
 *
 * 1. **字节透传**：请求体原样转发，响应体原样返回。不解析 JSON、不重序列化、
 *    不改一个字节。项目不变量 3 说「哈希只算原始字节」，而浏览器拿到的字节
 *    正是页面现场算哈希的对象——代理一旦碰过它，实时算的哈希就没有意义。
 * 2. **补浏览器发不出的请求头**：`Referer` 与 `User-Agent` 是 forbidden header，
 *    页面 `fetch` 设不了；浙江平台不给 Referer 就 302 到别处。
 * 3. **加 CORS 头**：两个上游都不回 `Access-Control-Allow-Origin`，
 *    浙江的 OPTIONS 预检直接 501。
 *
 * ## 它刻意不做的事
 *
 * - **不缓存**。实时模式的意义就是「上游改了我这边跟着改」，缓存等于把旧数据
 *   端给用户，还让人以为是新的。
 * - **不重试**。重试会把「一次请求」变成「多次请求」，时点语义就糊了；
 *   重试交给浏览器端，它知道自己在重试。
 * - **不做判定**。判定链在 `crates/judge`（wasm），不在这里。代理越薄，
 *   「哈希是谁算的」这个问题就越没有歧义。
 * - **不是开放转发**。只认下面两张表里的路径，别的一律 404——
 *   开放转发等于把 Worker 变成任意 HTTP 出口。
 *
 * ## 白名单为什么必须和 Rust 侧逐字对齐
 *
 * `crates/core/src/api.rs` 与 `crates/core/src/hzdata_source.rs` 里的
 * `BASE` / 路径 / `Referer` / `User-Agent` 是存证时真正发出去的请求。
 * 代理与它们不一致，实时拿到的字节就和存证那批不是同一类东西，
 * 「实时 vs 已存证」的双轨对比也就无从谈起。
 * `check-proxy-parity`（crates/gates/src/proxy.rs）逐字对账这张表，改一边就红。
 */

/** 浙江平台：POST + Referer。路径前缀 `/zj/`。 */
const ZJ = {
  origin: "https://data.zjzwfw.gov.cn",
  base: "/dopServer",
  methods: ["POST"],
  referer: "https://data.zjzwfw.gov.cn/dopServer/",
  // 与 api.rs 的三个端点同形。`{id}` 段在客户端已经过 api::enc 百分号编码，
  // 代理**不许**再解码重编——`%2B` 变回 `+` 上游就解不出来了。
  // 正则字面量里的 `/` 必须写成 `\/`——`[^/]` 会当场终止字面量，
  // 整份文件语法错。`check-proxy-parity` 把它当正则编译，编译不过就红。
  paths: [
    /^\/dataCatalog\/dataQueryPage$/,
    /^\/dataCatalog\/catalogDetail\/[^\/]+$/,
    /^\/dataCatalog\/catalogDataPreview\/[^\/]+$/,
  ],
};

/** 赛事受限数据接口（hzdata）：GET，无 Referer。路径前缀 `/hz/`。 */
const HZ = {
  origin: "https://hzdata.coze.site",
  base: "",
  methods: ["GET"],
  referer: null,
  // 与 hzdata_source.rs 的两个入口同形。`{sourceCode}` 直接进路径，不编码。
  paths: [/^\/api\/tables$/, /^\/api\/tables\/[^\/]+$/],
};

const ROUTES = { zj: ZJ, hz: HZ };

/**
 * 与 `api.rs` / `hzdata_source.rs` 逐字相同的 User-Agent。
 * Workers 默认的 `Cloudflare-Workers` UA 会被上游当爬虫拒掉。
 */
const UPSTREAM_UA = "Mozilla/5.0 assay/0.2";

/** 本 Worker 的版本，写进响应头，页面据此标注「这次取数走的是哪一版代理」。 */
const PROXY_VERSION = "1";

/**
 * 允许的页面来源。`ALLOWED_ORIGINS` 是逗号分隔的 `wrangler.toml` 变量；
 * 留空时退回下面这组（线上 GitHub Pages + 本地 trunk serve）。
 */
const DEFAULT_ORIGINS = [
  "https://qiaopengjun5162.github.io",
  "http://localhost:8080",
  "http://127.0.0.1:8080",
];

function allowedOrigins(env) {
  const raw = (env && env.ALLOWED_ORIGINS) || "";
  const list = raw
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  return list.length ? list : DEFAULT_ORIGINS;
}

/** 响应头里的取数时间。`Date` 头由 Workers 自己写，这里再给一个 ISO 形式便于页面直接显示。 */
function fetchedAt() {
  return new Date().toISOString();
}

function corsHeaders(request, env) {
  const origin = request.headers.get("Origin") || "";
  const ok = allowedOrigins(env).includes(origin);
  const h = new Headers();
  // 不回 `*`：白名单之外的来源拿不到头，浏览器会按 CORS 失败处理。
  if (ok) h.set("Access-Control-Allow-Origin", origin);
  h.set("Vary", "Origin");
  h.set("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
  h.set("Access-Control-Allow-Headers", "content-type");
  h.set("Access-Control-Max-Age", "86400");
  // 让页面能读到下面这几个 X-Assay-* 头（默认只有 safelisted 头可读）。
  h.set(
    "Access-Control-Expose-Headers",
    "X-Assay-Upstream, X-Assay-Fetched-At, X-Assay-Upstream-Status, X-Assay-Proxy-Version, X-Assay-Upstream-Content-Type",
  );
  return h;
}

/** 出错也要带 CORS 头，否则浏览器报的是 CORS 错误，真实原因被盖掉。 */
function fail(request, env, status, message) {
  const h = corsHeaders(request, env);
  h.set("Content-Type", "text/plain; charset=utf-8");
  h.set("Cache-Control", "no-store");
  return new Response(message + "\n", { status, headers: h });
}

/**
 * 解析 `/zj/<上游路径>` 或 `/hz/<上游路径>`。
 *
 * 路径用 `url.pathname` 原样取——Workers 的 URL 解析**保留**百分号编码，
 * 这正是我们要的：`api::enc` 编出来的 `%2B` / `%2F` / `%3D` 必须原样到上游。
 * 任何 `decodeURIComponent` 都会把 `%2F` 解成 `/`，白名单正则里的 `[^/]+`
 * 随即被绕过，同时上游也解不出 id。
 */
function route(url) {
  const m = /^\/(zj|hz)(\/.*)$/.exec(url.pathname);
  if (!m) return null;
  const [, key, rest] = m;
  const cfg = ROUTES[key];
  return { key, cfg, rest, upstreamPath: cfg.base + rest, search: url.search };
}

async function handle(request, env) {
  if (request.method === "OPTIONS") {
    // 预检在这里就地答掉，不转发上游：浙江的 OPTIONS 是 501。
    const h = corsHeaders(request, env);
    return new Response(null, { status: 204, headers: h });
  }

  const url = new URL(request.url);
  const r = route(url);
  if (!r) {
    return fail(
      request,
      env,
      404,
      "路径不在白名单：只接受 /zj/<浙江平台路径> 与 /hz/<hzdata 路径>",
    );
  }
  const { cfg, rest, upstreamPath, search } = r;

  if (!cfg.methods.includes(request.method)) {
    return fail(request, env, 405, `${r.key} 只接受 ${cfg.methods.join("/")}`);
  }
  // 白名单测的是**客户端给的路径**（`rest`），不是拼上 base 的 `upstreamPath`。
  // 正则按 `api.rs` / `hzdata_source.rs` 的端点字面量写，本来就不含 `/dopServer`；
  // 拿 `upstreamPath` 去测，浙江三个端点会**永远 404**（实测：POST
  // /zj/dataCatalog/dataQueryPage → 404「上游路径不在白名单：/dopServer/…」）。
  // hz 因为 base 是空串侥幸没事，所以这个错只在浙江那一侧显形。
  // `check-proxy-parity` 的 MUST_REJECT 把 `/dopServer/dataCatalog/dataQueryPage`
  // 列为必须拒掉，正是因为白名单不该认 base——两边判据必须是同一个对象。
  if (!cfg.paths.some((re) => re.test(rest))) {
    return fail(request, env, 404, `上游路径不在白名单：${rest}`);
  }

  const upstreamUrl = cfg.origin + upstreamPath + search;

  // 请求头：只放上游真正需要的，不把浏览器的 Cookie / 其它头带过去。
  const h = new Headers();
  h.set("User-Agent", UPSTREAM_UA);
  // **必须 identity**：Workers 的 fetch 默认协商 gzip/br 并自动解压。core 侧
  // `ureq` 不设 Accept-Encoding，存证的是未压缩字节；代理若让上游压缩再解压，
  // 浏览器拿到的虽然内容相同，但只要中间有任何重编码，哈希就对不上。
  h.set("Accept-Encoding", "identity");
  if (cfg.referer) h.set("Referer", cfg.referer);
  if (request.method === "POST") h.set("Content-Type", "application/json");

  const init = {
    method: request.method,
    headers: h,
    redirect: "manual",
    cf: { cacheTtl: 0, cacheEverything: false },
  };
  // 请求体原样透传，不读不解析——读一次就等于给了一处改它的机会。
  if (request.method !== "GET" && request.method !== "HEAD") {
    init.body = request.body;
  }

  const at = fetchedAt();
  let upstream;
  try {
    upstream = await fetch(upstreamUrl, init);
  } catch (e) {
    return fail(
      request,
      env,
      502,
      `取上游失败：${e && e.message ? e.message : e}`,
    );
  }

  // 响应体原样回传（不 await、不 text()、不 json()）。
  const out = new Headers();
  const ct = upstream.headers.get("Content-Type");
  if (ct) out.set("X-Assay-Upstream-Content-Type", ct);
  // 逐条复制 CORS 头（corsHeaders 里已经算好白名单）。
  for (const [k, v] of corsHeaders(request, env)) out.set(k, v);
  out.set("X-Assay-Upstream", upstreamUrl);
  out.set("X-Assay-Fetched-At", at);
  out.set("X-Assay-Upstream-Status", String(upstream.status));
  out.set("X-Assay-Proxy-Version", PROXY_VERSION);
  // 实时语义：浏览器与中间缓存都不许留副本。
  out.set("Cache-Control", "no-store, no-cache, must-revalidate");

  return new Response(upstream.body, { status: upstream.status, headers: out });
}

export default {
  async fetch(request, env) {
    try {
      return await handle(request, env);
    } catch (e) {
      return fail(
        request,
        env,
        500,
        `代理内部错误：${e && e.message ? e.message : e}`,
      );
    }
  },
};
