# The recorded demo site

https://arminkhaleghirod.github.io/DentalClarity/ is the DentalClarity web app without a server. It is the same Leptos app the server ships, built with the `static-demo` feature of `crates/dc-web`. API calls are answered in the browser from recordings of the full app in demo mode, so the site needs no key, costs nothing to run and sends nothing the visitor does anywhere.

A strip above every screen says that the AI text and audio are replayed. No answer is written, picked or varied by the demo itself.

## What it covers

| Part | In the demo |
|---|---|
| Patients and plans | All eight patients of the synthetic practice |
| Creating a presentation | Replays the recorded run, section by section, at its original speed. Written at the Standard level. |
| Editor | Sections, provenance, checks and details as recorded. Confirming note text, editing and reverting work. Edited text is not run through the checks. |
| Present mode | Every screen, with the staff side locked until the patient view is left |
| Languages and levels | All ten languages at Standard; English, Spanish and Vietnamese also at Simple and Detailed. A section whose translation failed its checks shows in English with a label, as in the app. |
| Narration | English and Spanish at Standard for every patient, and Vietnamese at Standard for Leo Tran. Other text has no Listen button. |
| Ask a question | Five or six recorded questions per patient, including ones the app declines. Free text needs the full app. |
| Booklet | The PDF in every language, before and after the clinical note text is confirmed. Not with edits. |
| Analytics | The sample office activity, as it was on the day of the recording |

Left out: writing a section again, new languages for edited text, narration of edited text, plan changes from Open Dental, and changing settings (read-only in demo mode as well).

What a visitor creates and changes stays in that browser's local storage. "Start over" clears it.

## How it works

- `src/net.rs` is the HTTP client the API modules use. With the feature on it is `src/replay/client.rs`, which hands each request to `src/replay/mod.rs`. A normal build contains none of this code.
- `src/replay/visit.rs` holds what the visitor did and applies it to the recordings. Its tests read every committed recording.
- `src/site.rs` has the sub-path the site is served under, set at build time.
- `crates/dc-web/demo/` holds the recordings: `practice.json`, and for each patient `run.json`, one file per language and level, the booklets, and `audio/`. Files load when a screen needs them.
- Progress is what the server reported during each run. The recording of Daniel Okafor, Leo Tran and Priya Shah was interrupted, so their step times come from the server's log of model calls instead; the text and total times are unaffected.

## Build

Needs Node, the `wasm32-unknown-unknown` target and [Trunk](https://trunkrs.dev).

```sh
node scripts/pages-demo/build.mjs
node scripts/pages-demo/serve.mjs
```

The first command writes `dist-pages/` for the path `/DentalClarity`. Another path can be given: `node scripts/pages-demo/build.mjs /my-fork`. The second serves the folder the way GitHub Pages does, at http://localhost:8090/DentalClarity/.

`.github/workflows/pages.yml` runs the same build on pushes to `main` that touch the web app and publishes the result. The repository's Pages source must be set to GitHub Actions.

## Record again

Record again when the pipeline, the patient screens' data or `fixtures/synthetic/practice.toml` changes in a way the demo should show. It calls paid models, about $4 for the whole practice.

1. Start a local server in demo mode with a fresh data folder and a low cap, for example `DC_DATA_DIR=<folder> DC_DEMO_MONTHLY_BUDGET_USD=5`. A full recording passes the per-visitor and per-network limits, so raise those constants in a local build and do not commit the change.
2. `DC_DB=<folder>/dentalclarity.db node scripts/pages-demo/record.mjs <raw folder>` saves the raw answers. It skips patients it already has.
3. `node scripts/pages-demo/pack.mjs <raw folder>` writes `crates/dc-web/demo/`. It needs ffmpeg.
4. `cargo test -p dc-web --features static-demo` checks that the recordings are complete.

`scripts/pages-demo/plan.mjs` lists the languages, levels, narration and questions to record. A new patient needs questions there.
