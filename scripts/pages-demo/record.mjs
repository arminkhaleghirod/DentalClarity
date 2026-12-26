// Records the synthetic practice for the static demo on GitHub Pages.
//
// For every patient this creates one presentation on a local demo server and
// saves what the API answers: the progress of the run, the presentation, the
// patient screens in each language and reading level, narration, the PDF
// booklet and a few answered questions. Nothing is rewritten; pack.mjs later
// turns the raw answers into the files the static demo loads.
//
// 1. Start a demo server with a fresh data folder and a small budget:
//      DC_DATA_DIR=<scratch folder> DC_DEMO_MONTHLY_BUDGET_USD=5 \
//        cargo run --release -p dc-server
//    A full recording goes past the demo's hourly and daily visitor limits.
//    Raise them in a local build for the recording; do not commit that.
// 2. Run from the repository root (Node 24 or newer, no npm packages):
//      node scripts/pages-demo/record.mjs <raw folder> [patient key ...]
// 3. node scripts/pages-demo/pack.mjs <raw folder>
//
// Options, as environment variables:
//   DC_URL     server address (default http://127.0.0.1:8080)
//   PARALLEL   patients recorded at the same time (default 2)
//   DC_DB      the server's dentalclarity.db. Needed for booklets in more
//              than one language: the script changes the language of its own
//              presentation there before each export. Also lets an
//              interrupted patient go on from the text already paid for.

import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { BOOKLET_LANGUAGES, narrated, QUESTIONS, VIEWS } from "./plan.mjs";

const BASE = process.env.DC_URL ?? "http://127.0.0.1:8080";
const PARALLEL = Number(process.env.PARALLEL ?? 2);
const DB = process.env.DC_DB;
const [raw, ...only] = process.argv.slice(2);
if (!raw) throw new Error("usage: node scripts/pages-demo/record.mjs <raw folder> [patient key ...]");
const NARRATION_PART = 12; // MAX_NARRATION_SENTENCES in dc-core

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const save = (path, data) => writeFileSync(path, JSON.stringify(data, null, 1));
mkdirSync(join(raw, "audio"), { recursive: true });
mkdirSync(join(raw, "booklets"), { recursive: true });

class Visitor {
  cookies = new Map();
  csrf = "";

  /** One request, tried again when the server had an internal error. */
  async call(method, path, body) {
    for (let attempt = 0; ; attempt++) {
      try {
        return await this.once(method, path, body);
      } catch (error) {
        if (error.status !== 500 || attempt === 4) throw error;
        await sleep(2000);
      }
    }
  }

  async once(method, path, body) {
    const headers = { Origin: BASE, "X-DC-CSRF": this.csrf };
    if (this.cookies.size) {
      headers.Cookie = [...this.cookies].map(([k, v]) => `${k}=${v}`).join("; ");
    }
    if (body !== undefined) headers["Content-Type"] = "application/json";
    const response = await fetch(BASE + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    for (const line of response.headers.getSetCookie()) {
      const [pair] = line.split(";");
      const at = pair.indexOf("=");
      const [name, value] = [pair.slice(0, at), pair.slice(at + 1)];
      if (value) this.cookies.set(name, value);
      else this.cookies.delete(name);
    }
    if (!response.ok) {
      const error = new Error(`${method} ${path}: ${response.status} ${await response.text()}`);
      error.status = response.status;
      throw error;
    }
    return response;
  }

  async json(method, path, body) {
    return (await this.call(method, path, body)).json();
  }

  async visit() {
    this.csrf = (await this.json("POST", "/api/visit", null)).csrf_token;
  }

  async present(id) {
    await this.json("POST", `/api/staff/presentations/${id}/present`, null);
  }

  async exit() {
    this.csrf = (await this.json("POST", "/api/present/exit", {})).csrf_token;
  }
}

/** Staff screens as a new visitor sees them, before anything is created. */
async function recordPractice() {
  const v = new Visitor();
  await v.visit();
  const patients = await v.json("GET", "/api/staff/patients?q=");
  const details = {};
  for (const p of patients) {
    details[p.patient_key] = await v.json("GET", `/api/staff/patients/${p.patient_key}`);
  }
  const analytics = {};
  for (const days of [7, 30, 90]) {
    analytics[days] = await v.json("GET", `/api/staff/analytics?days=${days}`);
  }
  save(join(raw, "practice.json"), {
    recorded_at: new Date().toISOString(),
    session: await v.json("GET", "/api/session").then(({ mode, practice_name }) => ({ mode, practice_name })),
    dashboard: await v.json("GET", "/api/staff/dashboard"),
    patients,
    details,
    analytics,
  });
  return patients.map((p) => p.patient_key);
}

/** The view in one language and level, once nothing in it is pending. */
async function variant(v, language, level) {
  for (let attempt = 0; ; attempt++) {
    let view = await v.json("POST", "/api/present/variant", { language, reading_level: level });
    while (view.sections.some((s) => s.variant === "pending")) {
      await sleep(700);
      view = await v.json("GET", `/api/present/content?language=${language}&level=${level}`);
    }
    // A section that could not reach the model is asked for again. One that
    // failed its checks stays unavailable, as in the app.
    if (attempt === 2 || view.sections.every((s) => s.variant === "ready")) return view;
  }
}

const clipId = (keys) => createHash("sha256").update(keys.join(",")).digest("hex").slice(0, 20);

/** Every narration clip the patient screens would ask for in `view`. */
async function narrate(v, view) {
  for (const section of view.sections) {
    for (const block of section.blocks) {
      for (let i = 0; i < block.sentences.length; i += NARRATION_PART) {
        const keys = block.sentences.slice(i, i + NARRATION_PART).map((s) => s.audio_key);
        const path = join(raw, "audio", clipId(keys));
        if (existsSync(`${path}.json`)) continue;
        for (let attempt = 0; ; attempt++) {
          try {
            const r = await v.call("GET", `/api/present/narration?keys=${keys.join(",")}`);
            writeFileSync(`${path}.wav`, Buffer.from(await r.arrayBuffer()));
            save(`${path}.json`, {
              offsets_ms: r.headers.get("x-dc-sentence-offsets").split(",").map(Number),
              duration_ms: Number(r.headers.get("x-dc-duration-ms")),
            });
            break;
          } catch (error) {
            if (attempt === 5) throw error;
            await sleep(10_000);
          }
        }
      }
    }
  }
}

/** Runs `use` on the server's database. */
function withDatabase(use) {
  const db = new DatabaseSync(DB);
  db.exec("PRAGMA busy_timeout = 10000");
  try {
    return use(db);
  } finally {
    db.close();
  }
}

const setLanguage = (id, language) =>
  withDatabase((db) => db.prepare("UPDATE presentations SET language = ? WHERE id = ?").run(language, id));

/**
 * Hands this script's unfinished presentation of `key` to the new visitor
 * `v`, as it was before notes were confirmed and questions asked. Sections
 * already derived stay cached, so nothing is paid for twice.
 */
function adopt(v, key) {
  const scope = createHash("sha256").update(v.cookies.get("dc_session")).digest("hex");
  return withDatabase((db) => {
    const row = db
      .prepare("SELECT id FROM presentations WHERE patient_key = ? ORDER BY created_at DESC LIMIT 1")
      .get(key);
    if (!row) return undefined;
    db.prepare("UPDATE presentations SET owner_scope = ?, language = 'en' WHERE id = ?").run(scope, row.id);
    db.prepare("DELETE FROM note_confirmations WHERE presentation_id = ?").run(row.id);
    db.prepare("DELETE FROM qa_conversations WHERE presentation_id = ?").run(row.id);
    return row.id;
  });
}

async function booklets(v, key, id, state) {
  for (const tag of BOOKLET_LANGUAGES) {
    if (tag !== "en" && !DB) continue;
    if (DB) setLanguage(id, tag);
    const pdf = await v.call("GET", `/api/staff/presentations/${id}/export`);
    writeFileSync(join(raw, "booklets", `${key}-${tag}-${state}.pdf`), Buffer.from(await pdf.arrayBuffer()));
  }
  if (DB) setLanguage(id, "en");
}

async function recordPatient(key) {
  const out = join(raw, `${key}.json`);
  if (existsSync(out)) return console.log(`${key}: already recorded`);
  const v = new Visitor();
  await v.visit();
  const detail = await v.json("GET", `/api/staff/patients/${key}`);
  const plan_key = detail.plans[0].plan_key;

  const framesFile = join(raw, `${key}.frames.json`);
  let id = DB && existsSync(framesFile) ? adopt(v, key) : undefined;
  if (!id) {
    const created = await v.json("POST", "/api/staff/presentations", {
      patient_key: key,
      plan_key,
      language: "en",
      reading_level: "standard",
    });
    id = created.presentation_id;
    const frames = [];
    for (let last = ""; ; await sleep(200)) {
      const job = await v.json("GET", `/api/staff/jobs/${created.job_id}`);
      const now = JSON.stringify([job.state, job.sections]);
      if (now !== last) frames.push(job);
      last = now;
      if (["succeeded", "needs_review", "failed"].includes(job.state)) break;
    }
    save(framesFile, frames);
  }
  const frames = JSON.parse(readFileSync(framesFile, "utf8"));
  const presentation = await v.json("GET", `/api/staff/presentations/${id}`);
  const versions = await v.json("GET", `/api/staff/presentations/${id}/versions`);
  console.log(`${key}: ${frames.at(-1).state} after ${frames.at(-1).elapsed_ms} ms, ` +
    presentation.sections.map((s) => `${s.key}=${s.visibility}`).join(" "));

  // Releasing and confirming are recorded ahead of time, so the demo has the
  // text for either choice a visitor makes.
  const released = {};
  for (const s of presentation.sections.filter((s) => s.can_release)) {
    const path = `/api/staff/presentations/${id}/sections/${encodeURIComponent(s.key)}/release`;
    released[s.key] = (await v.json("POST", path, null)).section;
  }
  const states = {};
  const record = async (state) => {
    await v.present(id);
    const views = {};
    for (const { name, language, level } of VIEWS) {
      views[name] = await variant(v, language, level);
    }
    states[state] = views;
    if (state === "unconfirmed") {
      for (const q of QUESTIONS[key]) await v.json("POST", "/api/present/qa", { question: q });
      states.conversation = await v.json("GET", "/api/present/qa");
    }
    for (const [name, view] of Object.entries(views)) {
      if (narrated(key, name)) await narrate(v, view);
    }
    await v.exit();
    await booklets(v, key, id, state);
  };
  await record("unconfirmed");
  const confirmed = {};
  for (const s of presentation.sections) {
    for (const b of s.blocks.filter((b) => b.needs_confirmation)) {
      const change = await v.json("POST", `/api/staff/presentations/${id}/confirm-note`, {
        section_key: s.key,
        field: b.field,
      });
      (confirmed[s.key] ??= []).push(b.field);
    }
  }
  if (Object.keys(confirmed).length) await record("confirmed");
  const { conversation, ...views } = states;
  save(out, {
    recorded_at: new Date().toISOString(),
    plan_key,
    frames,
    presentation,
    versions,
    released,
    confirmed,
    views,
    conversation,
    questions: await v.json("GET", `/api/staff/presentations/${id}/questions`),
  });
  const missing = Object.entries(views).flatMap(([state, set]) =>
    Object.entries(set).flatMap(([name, view]) =>
      view.sections.filter((s) => s.variant !== "ready").map((s) => `${state}/${name}/${s.key}`)));
  console.log(`${key}: done, ${missing.length} sections not available${missing.length ? `: ${missing.join(" ")}` : ""}`);
}

const keys = await recordPractice();
const queue = only.length ? only : keys;
await Promise.all(Array.from({ length: PARALLEL }, async () => {
  for (let key; (key = queue.shift()); ) {
    await recordPatient(key).catch((error) => {
      console.error(`${key}: ${error.message}`);
      process.exitCode = 1;
    });
  }
}));
