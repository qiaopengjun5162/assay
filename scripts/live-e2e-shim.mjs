// 只起代理服务、不跑断言：给 `just live-e2e` 的浏览器实测用（页面要向它取数）。
//
// 与 `scripts/proxy-local-check.mjs` 的 shim 是同一套转换，补 `duplex` 的理由见那边。
// 两个环境变量：
//   PORT             监听端口（默认 8787）
//   ALLOWED_ORIGINS  页面来源，逗号分隔。站点端口是动态挑的，不在 `DEFAULT_ORIGINS`
//                    里，所以按 `wrangler.toml` 的同名变量传进去——线上靠那个变量，
//                    本地靠这个。
import handler from "../proxy/src/index.js";
import http from "node:http";

const realFetch = globalThis.fetch;
globalThis.fetch = (input, init) => {
  const isStream =
    init && init.body && typeof init.body.getReader === "function";
  return isStream && !("duplex" in init)
    ? realFetch(input, { ...init, duplex: "half" })
    : realFetch(input, init);
};

const port = Number(process.env.PORT || 8787);
const allowed = process.env.ALLOWED_ORIGINS || "";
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
  const out = await handler.fetch(
    r,
    allowed ? { ALLOWED_ORIGINS: allowed } : {},
  );
  const buf = Buffer.from(await out.arrayBuffer());
  res.writeHead(out.status, Object.fromEntries(out.headers));
  res.end(buf);
  console.log(`${req.method} ${req.url} -> ${out.status} ${buf.length}B`);
});
await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
console.log(
  `代理 shim：http://127.0.0.1:${port}（来源白名单：${allowed || "DEFAULT_ORIGINS"}）`,
);
