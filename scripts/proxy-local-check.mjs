// 代理运行时实测：用 Node 当 Workers 运行时，把 Node req 转成 Web Request、
// 调 `proxy/src/index.js` 的 `fetch`、再把 Web Response 转回 Node res。
//
// ## 为什么需要它
//
// `check-proxy-parity`（`crates/gates/src/proxy.rs`）只对账**源码**（白名单正则与 Rust 侧端点逐字相同），
// 验不到「拼上 base 之后还能不能匹配」「字节是不是逐字透传」「405/404/OPTIONS/CORS
// 运行时成不成立」。2026-12-09 就是这么漏的：白名单拿拼了 `/dopServer` 的
// `upstreamPath` 去测，浙江三个端点**永远 404**，而对账门禁全绿。
//
// 代理尚未部署（D123），本地实测是部署前唯一能验运行时的手段。
//
// ## 为什么不进 `just check`
//
// 要打两个真实上游（hzdata / 浙江），联网且依赖对方可用性——上游抖一下就整条红，
// 塞进闸门只会让人绕过它。改完 `proxy/src/index.js` 或 `live.rs` 的取数计划后手动跑。
//
// ## 用法
//
//     just proxy-check        # 等价于 node scripts/proxy-local-check.mjs
//     PORT=8799 just proxy-check
import handler from "../proxy/src/index.js";
import http from "node:http";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";

// Node 的 fetch 对 ReadableStream body 要求 `duplex: "half"`，Workers 不要求。
// 这是**本地运行时差异**，不是代理逻辑：不给它打补丁，代理内部那句
// `fetch(upstreamUrl, { body: request.body })` 在 Node 里直接抛
// 「RequestInit: duplex option is required when sending a body」，
// 而代理会把它归成 502——实测时别把它读成「浙江取不到」。
// 只补 stream body 那一类：脚本自己发的请求（无 body / Buffer body）不受影响。
const realFetch = globalThis.fetch;
globalThis.fetch = (input, init) => {
  const isStream =
    init && init.body && typeof init.body.getReader === "function";
  return isStream && !("duplex" in init)
    ? realFetch(input, { ...init, duplex: "half" })
    : realFetch(input, init);
};

const port = Number(process.env.PORT || 8787);
const server = http.createServer(async (req, res) => {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  const body = chunks.length ? Buffer.concat(chunks) : undefined;
  const headers = Object.fromEntries(
    Object.entries(req.headers).filter(([k]) => k !== "host"),
  );
  const r = new Request(`http://127.0.0.1:${port}${req.url}`, {
    method: req.method,
    headers,
    body,
  });
  const out = await handler.fetch(r, {});
  const buf = Buffer.from(await out.arrayBuffer());
  res.writeHead(out.status, Object.fromEntries(out.headers));
  res.end(buf);
});
await new Promise((ok) => server.listen(port, "127.0.0.1", ok));

const sha = (b) => createHash("sha256").update(b).digest("hex");
const base = `http://127.0.0.1:${port}`;
const results = [];
const skipped = [];
const check = (name, ok, detail) => results.push({ name, ok, detail });

// 1) 字节透传：经代理 vs 直连上游，逐字节比 SHA-256（不变量 3 的实时侧）
const UP = "https://hzdata.coze.site/api/tables?page=1&size=1";
const direct = Buffer.from(
  await (
    await fetch(UP, {
      headers: {
        "User-Agent": "Mozilla/5.0 assay/0.2",
        "Accept-Encoding": "identity",
      },
    })
  ).arrayBuffer(),
);
const via = Buffer.from(
  await (await fetch(`${base}/hz/api/tables?page=1&size=1`)).arrayBuffer(),
);
check(
  "字节透传（经代理 == 直连上游）",
  sha(direct) === sha(via),
  `${direct.length}B ${sha(direct).slice(0, 12)} / ${via.length}B ${sha(via).slice(0, 12)}`,
);

// 2) 上游状态与实时语义头
const r1 = await fetch(`${base}/hz/api/tables?page=1&size=1`);
check(
  "X-Assay-Upstream-Status=200",
  r1.headers.get("X-Assay-Upstream-Status") === "200",
  String(r1.headers.get("X-Assay-Upstream-Status")),
);
check(
  "X-Assay-Upstream 印出真实上游地址",
  (r1.headers.get("X-Assay-Upstream") || "").startsWith(
    "https://hzdata.coze.site/",
  ),
  String(r1.headers.get("X-Assay-Upstream")),
);
check(
  "Cache-Control 不许留副本",
  (r1.headers.get("Cache-Control") || "").includes("no-store"),
  String(r1.headers.get("Cache-Control")),
);

// 3) CORS 白名单：内 vs 外
const okOrigin = await fetch(`${base}/hz/api/tables?page=1&size=1`, {
  headers: { Origin: "http://127.0.0.1:8080" },
});
check(
  "白名单 Origin 拿到 ACAO",
  okOrigin.headers.get("Access-Control-Allow-Origin") ===
    "http://127.0.0.1:8080",
  String(okOrigin.headers.get("Access-Control-Allow-Origin")),
);
const badOrigin = await fetch(`${base}/hz/api/tables?page=1&size=1`, {
  headers: { Origin: "https://evil.example" },
});
check(
  "非白名单 Origin 拿不到 ACAO",
  badOrigin.headers.get("Access-Control-Allow-Origin") === null,
  String(badOrigin.headers.get("Access-Control-Allow-Origin")),
);

// 4) OPTIONS 预检就地答掉（浙江的 OPTIONS 是 501，不能转发）
const opt = await fetch(`${base}/zj/dataCatalog/dataQueryPage`, {
  method: "OPTIONS",
  headers: { Origin: "http://127.0.0.1:8080" },
});
check("OPTIONS 就地 204", opt.status === 204, String(opt.status));

// 5) 方法不符 → 405（hz 只收 GET）
const bad = await fetch(`${base}/hz/api/tables`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: "{}",
});
check("hz 只收 GET → 405", bad.status === 405, String(bad.status));

// 6) 白名单外路径 → 404（不是开放转发）
const nf = await fetch(`${base}/hz/api/secret`);
check("白名单外上游路径 404", nf.status === 404, String(nf.status));
const nf2 = await fetch(`${base}/other/x`);
check("未知前缀 404", nf2.status === 404, String(nf2.status));

// 7) 浙江 POST 透传（要 Referer，浏览器发不出，代理补）
const zj = await fetch(`${base}/zj/dataCatalog/dataQueryPage`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify({ current: 1, size: 1 }),
});
const zjBody = Buffer.from(await zj.arrayBuffer());
check(
  "浙江 POST 拿到 200",
  zj.status === 200,
  `${zj.status} ${zjBody.length}B`,
);
check(
  "浙江响应是 JSON（不是 302 到别处）",
  (zj.headers.get("X-Assay-Upstream-Content-Type") || "").includes("json"),
  String(zj.headers.get("X-Assay-Upstream-Content-Type")),
);

// 8) 前端**真实会发**的两个浙江端点。`live.rs` 拼的是
//    `{prefix}/dataCatalog/{catalogDetail,catalogDataPreview}/{enc(id)}`，**不带**
//    `/dopServer`（base 由代理拼）——这两条正是修白名单之前永远 404 的那两条。
//    id 从产物现读：写死一个 id 会在换批后变成一条永远 404 的假红。
//    读不到产物就**跳过并说清**（跳过不等于守住了）。
let ID = "";
try {
  const data = JSON.parse(
    await readFile(new URL("../web/data.json", import.meta.url), "utf8"),
  );
  ID = data?.datasets?.[0]?.id ?? "";
} catch (e) {
  skipped.push(`读不到 web/data.json（${e.message}）：详情/样例两条本轮没人守`);
}
if (!ID) {
  skipped.push(
    "web/data.json 里没有可用的 dataset id：详情/样例两条本轮没人守",
  );
} else {
  // 与 `zj::enc` 逐字同规则：只换 `+` `/` `=` 三个字符。
  const enc = (s) =>
    s.replace(/\+/g, "%2B").replace(/\//g, "%2F").replace(/=/g, "%3D");
  const detail = await fetch(
    `${base}/zj/dataCatalog/catalogDetail/${enc(ID)}`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    },
  );
  const detailBody = Buffer.from(await detail.arrayBuffer());
  check(
    "详情端点 200 + JSON",
    detail.status === 200 &&
      (detail.headers.get("X-Assay-Upstream-Content-Type") || "").includes(
        "json",
      ),
    `${detail.status} ${detailBody.length}B ${detail.headers.get("X-Assay-Upstream-Content-Type")}`,
  );

  const prev = await fetch(
    `${base}/zj/dataCatalog/catalogDataPreview/${enc(ID)}`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      // 与 `live.rs::preview_request` 的请求体逐字相同（`PREVIEW_SIZE` = 10）。
      body: JSON.stringify({ current: 1, size: 10 }),
    },
  );
  const prevBody = Buffer.from(await prev.arrayBuffer());
  check(
    "样例端点 200 + JSON",
    prev.status === 200 &&
      (prev.headers.get("X-Assay-Upstream-Content-Type") || "").includes(
        "json",
      ),
    `${prev.status} ${prevBody.length}B ${prev.headers.get("X-Assay-Upstream-Content-Type")}`,
  );
}

// 9) 编码保真：`%2F` 不能被解码成 `/`——解码会让白名单的 `[^/]+` 当场失效
//    （`a%2Fb` 变两段，路径穿越），上游也解不出 id。`X-Assay-Upstream` 印的是
//    代理真正发出去的地址，直接读它。
const slash = await fetch(`${base}/zj/dataCatalog/catalogDetail/a%2Fb`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: "{}",
});
check(
  "`%2F` 不解码（上游收到的是一个路径段）",
  (slash.headers.get("X-Assay-Upstream") || "").endsWith(
    "/dataCatalog/catalogDetail/a%2Fb",
  ),
  String(slash.headers.get("X-Assay-Upstream")),
);

server.close();
for (const r of results)
  console.log(`${r.ok ? "OK  " : "FAIL"} ${r.name} — ${r.detail}`);
for (const s of skipped) console.log(`SKIP ${s}`);
const failed = results.filter((r) => !r.ok).length;
console.log(
  failed
    ? `RESULT=FAIL(${failed})`
    : `RESULT=PASS(${results.length}${skipped.length ? `, ${skipped.length} 跳过` : ""})`,
);
process.exit(failed ? 1 : 0);
