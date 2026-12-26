// Serves a static demo build the way GitHub Pages does: under a sub-path,
// `/x` from `x.html`, and 404.html with status 404 for anything unknown.
//
//   node scripts/pages-demo/serve.mjs [base path] [folder] [port]

import { createReadStream, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, resolve, sep } from "node:path";

const base = (process.argv[2] ?? "/DentalClarity").replace(/\/+$/, "");
const folder = resolve(process.argv[3] ?? "dist-pages");
const port = Number(process.argv[4] ?? 8090);
const TYPES = {
  ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css",
  ".wasm": "application/wasm", ".json": "application/json", ".svg": "image/svg+xml",
  ".mp3": "audio/mpeg", ".pdf": "application/pdf",
};
const isFile = (path) => statSync(path, { throwIfNoEntry: false })?.isFile();

createServer((request, response) => {
  const path = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
  const wanted = path.startsWith(`${base}/`) ? resolve(folder, `.${path.slice(base.length)}`) : "";
  const inside = wanted === folder || wanted.startsWith(folder + sep);
  const found = inside && [wanted, `${wanted}.html`, join(wanted, "index.html")].find(isFile);
  const file = found || join(folder, "404.html");
  response.writeHead(found ? 200 : 404, {
    "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
  });
  createReadStream(file).pipe(response);
}).listen(port, "127.0.0.1", () => console.log(`http://localhost:${port}${base}/`));
