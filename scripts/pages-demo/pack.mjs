// Turns a raw recording (record.mjs) into the files the static demo loads,
// under crates/dc-web/demo/. Needs ffmpeg on the path.
//
//   node scripts/pages-demo/pack.mjs <raw folder>
//
// Text is copied as it was answered. Only ids of the recording visitor and
// the long narration keys are replaced, and WAV clips become MP3.

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { BOOKLET_LANGUAGES, narrated, VIEWS } from "./plan.mjs";

const raw = process.argv[2];
if (!raw) throw new Error("usage: node scripts/pages-demo/pack.mjs <raw folder>");
const OUT = "crates/dc-web/demo";
const NARRATION_PART = 12; // MAX_NARRATION_SENTENCES in dc-core
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const write = (path, data) => writeFileSync(path, `${JSON.stringify(data)}\n`);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const clipId = (keys) => createHash("sha256").update(keys.join(",")).digest("hex").slice(0, 20);

rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });

const practice = read(join(raw, "practice.json"));
write(join(OUT, "practice.json"), {
  recorded_at: practice.recorded_at,
  practice_name: practice.session.practice_name,
  dashboard: practice.dashboard,
  patients: practice.patients,
  details: practice.details,
  analytics: practice.analytics,
});

const audio = new Map(); // output path -> source WAV
for (const key of Object.keys(practice.details)) {
  const r = read(join(raw, `${key}.json`));
  const dir = join(OUT, key);
  mkdirSync(join(dir, "audio"), { recursive: true });

  write(join(dir, "run.json"), {
    recorded_at: r.recorded_at,
    plan_key: r.plan_key,
    views: VIEWS.map((v) => v.name),
    frames: r.frames.map((f) => ({ ...f, job_id: "", presentation_id: "" })),
    presentation: { ...r.presentation, id: "", job_id: "" },
    versions: r.versions,
    released: r.released,
    conversation: r.conversation,
    questions: { ...r.questions, presentation_id: "" },
  });

  for (const { name } of VIEWS) {
    const clips = {};
    // `<clip>.<sentence>` for narrated text, empty for the rest.
    const section = (s) => ({
      ...s,
      blocks: s.blocks.map((b) => ({
        ...b,
        sentences: b.sentences.map((sentence, i) => {
          if (!narrated(key, name)) return { ...sentence, audio_key: "" };
          const part = Math.floor(i / NARRATION_PART) * NARRATION_PART;
          const id = clipId(b.sentences.slice(part, part + NARRATION_PART).map((x) => x.audio_key));
          clips[id] ??= read(join(raw, "audio", `${id}.json`)).offsets_ms;
          audio.set(join(dir, "audio", `${id}.mp3`), join(raw, "audio", `${id}.wav`));
          return { ...sentence, audio_key: `${id}.${i - part}` };
        }),
      })),
    });
    const view = r.views.unconfirmed[name];
    const confirmed = {};
    for (const s of r.views.confirmed?.[name].sections ?? []) {
      if (!same(s, view.sections.find((x) => x.key === s.key))) confirmed[s.key] = section(s);
    }
    write(join(dir, `${name}.json`), {
      view: { ...view, sections: view.sections.map(section) },
      confirmed,
      clips,
    });
  }

  for (const state of Object.keys(r.views)) {
    for (const language of BOOKLET_LANGUAGES) {
      copyFileSync(
        join(raw, "booklets", `${key}-${language}-${state}.pdf`),
        join(dir, `booklet-${language}-${state}.pdf`),
      );
    }
  }
}

const run = promisify(execFile);
const queue = [...audio];
await Promise.all(Array.from({ length: Math.ceil(cpus().length / 2) }, async () => {
  for (let next; (next = queue.pop()); ) {
    const [to, from] = next;
    // Constant bit rate, so seeking to a sentence lands where it should.
    await run("ffmpeg", ["-v", "error", "-y", "-i", from, "-map_metadata", "-1",
      "-ac", "1", "-ar", "24000", "-c:a", "libmp3lame", "-b:a", "32k", to]);
  }
}));
console.log(`${OUT}: ${Object.keys(practice.details).length} patients, ${audio.size} clips`);
