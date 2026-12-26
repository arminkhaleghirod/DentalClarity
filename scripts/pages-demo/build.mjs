// Builds the static demo for GitHub Pages (docs/STATIC_DEMO.md).
//
//   node scripts/pages-demo/build.mjs [base path] [output folder]
//
// The base path is where the site is served, `/DentalClarity` by default;
// use `/` for a site at the root. The output folder is `dist-pages`. Needs
// the wasm32-unknown-unknown target and Trunk; no npm packages.

import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const web = join(root, "crates/dc-web");
const base = (process.argv[2] ?? "/DentalClarity").replace(/\/+$/, "");
const out = resolve(process.argv[3] ?? join(root, "dist-pages"));
if (base && !/^(\/[A-Za-z0-9._-]+)+$/.test(base)) throw new Error(`not a base path: ${base}`);

const trunk = spawnSync(
  "trunk",
  ["build", "--release", "--features", "static-demo", "--public-url", `${base}/`, "--dist", out],
  { cwd: web, stdio: "inherit", env: { ...process.env, DC_WEB_BASE: base } },
);
if (trunk.error) throw trunk.error;
if (trunk.status !== 0) process.exit(trunk.status ?? 1);

cpSync(join(web, "demo"), join(out, "demo"), { recursive: true });

const page = readFileSync(join(out, "index.html"), "utf8")
  .replace('href="/favicon.svg"', `href="${base}/favicon.svg"`);
writeFileSync(join(out, "index.html"), page);

// GitHub Pages serves `patients.html` at `/patients`, so the known screens
// answer 200 on a refresh. 404.html covers every other address.
const { details } = JSON.parse(readFileSync(join(web, "demo/practice.json"), "utf8"));
const screens = ["404", "present", "patients", "presentations", "analytics", "settings"];
for (const [key, patient] of Object.entries(details)) {
  screens.push(`patients/${key}`, `presentations/${key}-1`);
  for (const plan of patient.plans) screens.push(`patients/${key}/plans/${plan.plan_key}/new`);
}
for (const screen of screens) {
  const file = join(out, `${screen}.html`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, page);
}
// Without this file GitHub Pages runs the site through Jekyll.
writeFileSync(join(out, ".nojekyll"), "");

// The output is public: stop if anything that looks like a key or a server
// address got in.
const FORBIDDEN = [/sk-or-[A-Za-z0-9-]{8}/, /\bAKIA[0-9A-Z]{16}\b/, /fly\.dev/, /openrouter\.ai/, /127\.0\.0\.1/];
let bytes = 0;
let replays = false;
for (const entry of readdirSync(out, { recursive: true, withFileTypes: true })) {
  if (!entry.isFile()) continue;
  const file = join(entry.parentPath, entry.name);
  bytes += statSync(file).size;
  if (/\.(mp3|pdf)$/.test(file)) continue;
  const text = readFileSync(file, "latin1");
  // The storage key in src/replay/mod.rs, so a build that lost the feature
  // and would look for a server is caught here.
  if (file.endsWith(".wasm")) replays ||= text.includes("dentalclarity-demo");
  const found = FORBIDDEN.find((pattern) => pattern.test(text));
  if (found) throw new Error(`${file} matches ${found}`);
}
if (!replays) throw new Error("the web app was built without the static-demo feature");
console.log(`${out}: ${(bytes / 1e6).toFixed(1)} MB, served at ${base || "/"}`);
