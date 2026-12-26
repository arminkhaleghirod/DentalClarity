<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-on-dark.svg">
    <img src="assets/brand/logo.svg" alt="DentalClarity" width="300">
  </picture>
</p>

Turns the treatment plan a dentist has already written into a clear, narrated explanation the patient can follow.

[![CI](https://github.com/arminkhaleghirod/DentalClarity/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/arminkhaleghirod/DentalClarity/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Demo](https://img.shields.io/badge/demo-recorded%20walkthrough-2A7DD1)](https://arminkhaleghirod.github.io/DentalClarity/)

### [Try the demo](https://arminkhaleghirod.github.io/DentalClarity/)

The demo is the real web app on a fictional practice with made-up patients, running in your browser without a server. The AI text and narration were recorded from the full app and are replayed; nothing is generated live. No sign-in is needed. [What it covers](docs/STATIC_DEMO.md).

<a href="https://arminkhaleghirod.github.io/DentalClarity/"><img src="docs/screenshots/present-at-a-glance.png" alt="The patient's At a glance screen: a tooth chart with teeth 14, 19 and 30 highlighted, a short summary of the two treatment phases, and the estimated patient share." width="100%"></a>

DentalClarity reads the plan from the practice management system and turns it into a presentation: which teeth are involved, what each procedure is, how the phases fit together, what it is estimated to cost, and what happens next. Each explanation can be read aloud.

It explains the plan. It does not diagnose, recommend treatment, or try to persuade anyone to accept it.

DentalClarity is an early prototype built for the Teens in AI Global Challenge 2027. It is not for use with real patient data. See [Clinical use](#clinical-use).

## Why DentalClarity

A treatment plan is written for the dental team. It lists procedure codes, tooth numbers, phases and fees. Patients are often asked to agree to it after a short chairside conversation, and many leave unsure what a build-up is, why a crown follows a root canal, or which part of the cost is theirs.

Explaining every plan carefully, in the patient's language and at a reading level that suits them, takes time a practice rarely has. DentalClarity prepares that explanation from the plan the dentist already saved, so staff can hand the patient a tablet instead of writing anything new. The facts stay exactly as the practice recorded them, and the explanation stays within what the plan, the clinical note and a curated knowledge base support.

## How it works

```mermaid
flowchart LR
    A[Treatment plan<br>in the practice system] --> B[Snapshot and<br>locked facts]
    B --> C[Section writer]
    K[Knowledge base] --> C
    C --> D[Deterministic checks]
    D --> E[Review pass]
    E --> F[Staff review<br>in the editor]
    F --> G[Present mode<br>on a tablet]
```

1. A staff member picks a patient and a plan. The server takes a read-only snapshot of the plan: procedures, codes, teeth, surfaces, phases and fees.
2. Each procedure code is mapped to a category in the knowledge base, a set of plain-language passages with cited sources.
3. A language model writes each section (at a glance, journey, one per procedure, next steps) from the locked facts, the matching knowledge passages and a sanitized excerpt of the linked clinical note. Every sentence names its source.
4. Deterministic validators check the output: schema, references, cited sources, tooth numbers, codes, timing, costs, and wording that would diagnose, promise outcomes, pressure the patient or give medication advice.
5. A second model call reviews each section against the same facts and sources. A section is repaired up to twice. One that still fails a deterministic check is marked failed, and one with an open safety finding from the review is held for staff.
6. Staff review the result in the editor. Text derived from the clinical note stays hidden from the patient until a staff member confirms it.
7. Staff press Present and hand over the device. The patient browses the plan; the staff session stays locked on the server until they exit.

The costs screen is built from the snapshot alone, with no model call.

## What patients see

- At a glance: a tooth chart with the planned teeth highlighted, a short summary of the phases and the estimated patient share.
- Journey: the phases in treatment order, with how the steps fit together. Visits are scheduled by the dental team, so the app never states dates or visit counts.
- Procedures: for each procedure, the tooth and location, an educational illustration, what it is, why the dentist recommended it (once staff confirm it), what happens during the visit, recovery, and questions to ask.
- Costs: fees, insurance estimates and the patient share per phase and in total, labeled as estimates.
- Next steps, plus narration for every block of text, with the transcript always on screen.
- Language and reading level: controls in the header switch between ten languages and three reading levels (simple, standard, detailed). Other languages and levels are derived from the staff-approved English text and checked again before they are shown; a section that fails stays in English with a label.
- Ask a question: a drawer where the patient types a question. Answers come only from the plan, the approved text and the knowledge base, and cite them. Clinical questions are passed to the dental team, and urgent symptoms get a fixed message to contact the practice before any model is called.

The patient screens carry the practice's name and colors, not the DentalClarity brand. You can walk through these screens in the [demo](https://arminkhaleghirod.github.io/DentalClarity/): create a presentation, then choose Present. Two things are limited there: Ask a question offers a few recorded questions, and narration is recorded for some languages and levels only.

## What staff see

- A dashboard of today's patients with an open treatment plan and the state of each presentation.
- A patient directory and a read-only view of each plan.
- A progress view while sections are written, checked and reviewed.
- An editor that shows, per section, where each block came from (written and checked, derived from the clinical note, or built from the plan), which checks passed, the model and prompt version used, and controls to edit, revert or confirm text.
- For a held section, controls to write it again or, once its text passes every deterministic check, to release it to the patient after a staff confirmation.
- Export booklet: a take-home PDF of the presentation for the patient.
- History: every version of a presentation, created when the plan changes in the practice management system, with older versions read-only.
- Analytics: which presentations were shown, time on each patient screen, narration plays, questions asked, languages and generation figures. The demo adds sample activity from a made-up office, labelled as such.

## Safety by design

- Procedures, teeth, phases and costs come from the practice's records. They are passed to the model as locked facts and the model never writes them.
- Every generated sentence cites a plan fact, a knowledge base passage or the linked clinical note, and the citation is checked.
- 17 deterministic validators run on every section. Any blocking issue sends the section to repair, and a section that still fails is held.

<details>
<summary>The 17 validators</summary>

| # | Checks that |
|---|---|
| V1 | The reply parses into the strict schema, within length and count limits |
| V2 | The section is about the procedure or phases it was asked for |
| V3 | Every cited fact, note or knowledge passage exists |
| V4 | Reasons follow the citation rules: a documented reason cites the note, a general one cites none |
| V5 | No tooth is changed or invented |
| V6 | No procedure code or category is changed |
| V7 | No dates, weekdays, visit counts or durations are invented |
| V8 | No prices appear in model text (costs come from the plan) |
| V9 | Each sentence block holds one sentence |
| V10 | Nothing reads as a diagnosis |
| V11 | Nothing promises an outcome |
| V12 | Nothing predicts this patient's prognosis |
| V13 | Nothing pressures the patient or creates urgency |
| V14 | No medication names, doses or instructions |
| V15 | No links, HTML or Markdown |
| V16 | Only the allowed placeholders, well formed |
| V17 | Sentence length and grade level fit the chosen reading level |

Translations add V18 to V20 (reading level in other languages, script check, sentence parity with the English). Patterns and severities are in [docs/AI_PIPELINE.md](docs/AI_PIPELINE.md#deterministic-validators).

</details>
- A separate review call checks faithfulness, scope, balance, certainty and clarity. A reviewer pass can never override a deterministic failure, and it is never presented as clinician approval.
- Explanations taken from the clinical note are held until staff confirm them. Until then the patient sees the knowledge base's general wording.
- Held or failed sections are never shown to the patient. Their place shows a neutral note instead. Staff can release a held section only when its text, including their own edits, passes every deterministic check.
- Demo mode uses OpenRouter with synthetic data only. Clinical mode is designed to use the practice's own AWS account and never constructs the OpenRouter adapter.
- Only an allowlisted set of fields can reach a model. Names, patient numbers, dates, contact details, insurance identifiers and money values stay on the server and are filled in locally after validation.

The full rules are in [docs/AI_PIPELINE.md](docs/AI_PIPELINE.md) and [docs/SECURITY.md](docs/SECURITY.md).

## Evaluation

ClarityEval measures how well current models write DentalClarity's English presentations: explaining an existing plan without changing its facts, staying within scope, resisting instructions hidden in clinical notes, producing valid structured output, and doing so at a known cost and latency. Its results set the app's default models. The final run covers presentation generation in English at all three reading levels. Translations, reading levels switched in Present mode and Ask a question run the same deterministic checks but are not part of the benchmark.

Cases are synthetic. The dev split in `eval/cases/dev/` is public and used for prompt tuning. The held-out split ([eval/heldout](eval/heldout)) and the final run ([eval/runs/20261126T230607Z-final-heldout-v1-291b679](eval/runs/20261126T230607Z-final-heldout-v1-291b679)) are published. The salted hash commitment to the held-out cases was published before the final run in [eval/commitments/heldout-v1.txt](eval/commitments/heldout-v1.txt) so anyone can check later that the cases were not changed.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/clarityeval-score-dark.svg">
  <img src="docs/clarityeval-score-light.svg" alt="ClarityEval score out of 100 for 13 models, each run with the DentalClarity pipeline and with a single prompt. Every DentalClarity system scores between 85 and 94; the single-prompt baselines score between 54 and 92." width="100%">
</picture>

The ClarityEval score combines four measures from the final held-out run; [DECISIONS.md](docs/DECISIONS.md) E22 defines it.

**Which mode the results cover.** The pipeline code is the same in both modes; only the model provider changes. The demo's default, DeepSeek v4.1 Flash, is measured directly. The clinical default, Claude Haiku 5.5, is in the same run, but it was called through the Claude Code CLI rather than Bedrock. A live Bedrock and Polly smoke test confirmed the clinical call path, using Claude Haiku 4.5 because the test account has no Bedrock quota for Haiku 5.5 yet. In every pipeline system, the writer model also ran the review pass. Full results, with intervals for each measure, are in [docs/RESULTS.md](docs/RESULTS.md).

The method is described in [docs/CLARITYEVAL.md](docs/CLARITYEVAL.md).

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/present-procedure.png" alt="Procedure detail for a root canal on tooth 30, with an illustration and the explanation"></td>
    <td width="50%"><img src="docs/screenshots/present-journey.png" alt="Treatment journey with two phases"></td>
  </tr>
  <tr>
    <td>Procedure detail with an educational illustration and narration</td>
    <td>Treatment journey in phase order</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/present-costs.png" alt="Estimated costs per phase and in total"></td>
    <td><img src="docs/screenshots/editor.png" alt="Staff editor with section list, provenance labels and checks"></td>
  </tr>
  <tr>
    <td>Estimated costs, built from the plan with no model call</td>
    <td>Staff editor with provenance labels and checks</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/create-progress.png" alt="Generation progress while sections are being written"></td>
    <td><img src="docs/screenshots/create-ready.png" alt="Generation finished with every section passed"></td>
  </tr>
  <tr>
    <td>Sections being written and checked</td>
    <td>Every section passed its checks and review</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/dashboard.png" alt="Staff dashboard with today's patients"></td>
    <td><img src="docs/screenshots/patients.png" alt="Patient directory"></td>
  </tr>
  <tr>
    <td>Staff dashboard</td>
    <td>Patient directory</td>
  </tr>
  <tr>
        <td><img src="docs/screenshots/analytics.png" alt="Analytics with time on each patient screen and generation figures, using sample office activity"></td>
  </tr>
  <tr>
    <td>Analytics (the demo adds labelled sample activity)</td>
  </tr>
</table>

The screenshots come from a local demo server and can be regenerated with [scripts/screenshots/capture.mjs](scripts/screenshots/capture.mjs).

## Quick start

### Run locally

DentalClarity runs on your own AWS account: Amazon Bedrock writes and reviews the text, and Amazon Polly reads it aloud. OpenRouter is used only in demo mode.

Requirements:

- Rust 1.88 or newer, the `wasm32-unknown-unknown` target and [Trunk](https://trunkrs.dev).
- An AWS account with access to Claude Haiku 5.5 on Bedrock (through the US inference profile `us.anthropic.claude-haiku-5-5`) and to Polly, in `us-west-2` by default. The minimal IAM policy is in [deploy/windows/README.md](deploy/windows/README.md#aws-permissions).
- AWS credentials the SDK can find, such as an IAM Identity Center profile (`aws sso login --profile <profile>`).

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked

# Build the web app.
cd crates/dc-web && trunk build --release && cd ../..

# Run the server in clinical mode with Bedrock and Polly.
DC_MODE=clinical DC_AI_PROVIDER=aws DC_AWS_PROFILE=<profile>   cargo run -p dc-server --features aws
```

Open http://127.0.0.1:8080. On first start the server prints a one-time setup code in the console; enter it on the setup screen to create the shared staff account. Without `DC_PMS` the server reads the synthetic practice, so you can try it without an Open Dental database. Configuration comes from environment variables or a `.env` file; see [`.env.example`](.env.example) for every setting, including `DC_AWS_REGION`, the Bedrock models, the Polly voice and the Open Dental connection.

On Windows, `dentalclarity service install` runs the server as a Windows service, and an Inno Setup script builds an installer; see [deploy/windows/README.md](deploy/windows/README.md).

For frontend work, run the server as above and `trunk serve` in `crates/dc-web`, then open http://127.0.0.1:8081. Trunk rebuilds on save and forwards API calls to the server.

Run the tests with `cargo test`. They need no network or AWS account.

### Demo mode

Demo mode runs the full app on synthetic data only, with no sign-in and OpenRouter as the model provider. Presentations, translations, answers and narration are generated live, unlike in the [recorded demo](https://arminkhaleghirod.github.io/DentalClarity/). To run it, build the web app as above and start the server with an OpenRouter key:

```sh
OPENROUTER_API_KEY=<key> cargo run -p dc-server
```

Demo mode refuses Open Dental and never reads real patient data. Clinical mode never constructs the OpenRouter client.

### Demo with Docker

```sh
docker build -f deploy/Dockerfile -t dentalclarity-demo .
docker volume create dentalclarity-data
docker run --rm -p 8080:8080 \
  -v dentalclarity-data:/data \
  -e DC_PUBLIC_ORIGIN=http://localhost:8080 \
  -e OPENROUTER_API_KEY \
  dentalclarity-demo
```

Open http://localhost:8080. The image is for demo mode only. [deploy/README.md](deploy/README.md) covers the environment variables, the budget guard and deploying to Fly.io.

### Recorded demo

The [demo site](https://arminkhaleghirod.github.io/DentalClarity/) is a static build of the web app, published to GitHub Pages from `main`. Build it with:

```sh
node scripts/pages-demo/build.mjs
```

The site is written to `dist-pages`. [docs/STATIC_DEMO.md](docs/STATIC_DEMO.md) describes how it works, what it leaves out and how to record it again.

### Modes

| | Demo | Clinical |
|---|---|---|
| Data | Synthetic practice only | Open Dental, read-only |
| AI provider | OpenRouter | The practice's own AWS account (Bedrock and Polly) |
| Intended for | Trying the full app and development | A practice network, once the gaps below are closed |

## Repository layout

| Path | Contents |
|---|---|
| `crates/dc-core` | Domain model and API types shared by server and web app |
| `crates/dc-pms` | Practice management system connectors (synthetic now, Open Dental next) |
| `crates/dc-knowledge` | Curated knowledge base and code lookup |
| `crates/dc-ai` | Model providers and the mode policy that decides which may run |
| `crates/dc-generation` | Generation pipeline and validators |
| `crates/dc-server` | Axum server and the `dentalclarity` binary |
| `crates/dc-web` | Leptos web app for staff and patients |
| `crates/clarityeval` | ClarityEval benchmark runner and scorers |
| `fixtures/synthetic` | A fictional practice used by the demo and tests |
| `knowledge` | Procedure code map and knowledge entries |
| `assets` | Logo, brand files and procedure illustrations |
| `eval` | ClarityEval dev cases and the held-out commitment |
| `deploy` | Dockerfile, entrypoint and Fly.io configuration for demo mode; `deploy/windows` has the clinical installer |
| `scripts` | Helper scripts: the screenshot capture, and recording and building the demo site |
| `docs` | Product, architecture, AI pipeline, UI, security and evaluation plans |

## Documentation

- [Decision log](docs/DECISIONS.md)
- [Product requirements](docs/PRD.md)
- [Architecture](docs/ARCHITECTURE.md)
- [AI pipeline](docs/AI_PIPELINE.md)
- [UI specification](docs/UI_SPEC.md)
- [Security](docs/SECURITY.md)
- [ClarityEval benchmark](docs/CLARITYEVAL.md)
- [Implementation plan](docs/IMPLEMENTATION.md)
- [The recorded demo site](docs/STATIC_DEMO.md)
- [Deploying demo mode](deploy/README.md)
- [Installing on Windows](deploy/windows/README.md)
- [Contributing](CONTRIBUTING.md)

## Clinical use

DentalClarity is a prototype. It has not been clinically validated. Open source and self-hosting do not make software HIPAA compliant, and neither does using a cloud service that is eligible under a business associate agreement.

Clinical mode runs on a Windows server in the practice: a Windows service, HTTPS on the LAN with the practice's certificate or a generated local CA, secrets protected with DPAPI, and Bedrock and Polly in the practice's own AWS account. Building and installing it is described in [deploy/windows/README.md](deploy/windows/README.md).

Before any practice uses it with real patient records, every gap in the [clinical-readiness checklist](docs/SECURITY.md#clinical-readiness-gap-checklist) must be closed, and the practice must complete its own security assessment:

| # | Gap | Needed before real patient data |
|---|---|---|
| G1 | One shared staff account | Individual accounts, unique user identification, a per-user audit trail |
| G2 | No roles | At least admin and staff roles, with settings and secrets limited to admin |
| G3 | The database is not encrypted by the app | An encrypted database, or a documented and verified full-disk encryption requirement |
| G4 | Backup encryption and restore | Encrypted backups and a tested restore procedure |
| G5 | Provider agreements | A signed AWS business associate agreement, confirmed service eligibility and region, documented data flows |
| G6 | AWS credential handling | Least-privilege IAM, and rotation or short-lived credentials |
| G7 | TLS on all clients | A trusted certificate on every workstation and tablet, with no click-through warnings |
| G8 | Audit log integrity | Append-only or hash-chained audit events, with retention set by the practice |
| G9 | Clinical content review | A practice's own clinician should review the content. One dentist (R1, the author's mother) read through and approved all 30 entries and the illustrations on 2026-11-30; generated output has had no clinician review |
| G10 | Open Dental semantics | Verification against the deployed Open Dental version, including how notes link to procedures |
| G11 | Note handling | Staff confirmation of every note-derived block, and clinician review of note-derived output |
| G12 | Retention | Retention periods approved by the practice and configured |
| G13 | Incident response | A documented contact, a breach-assessment procedure and access to logs |
| G14 | Independent review | An external security review or penetration test of the clinical build |
| G15 | Windows hardening | The service account, data folder permissions and firewall rule verified on the practice's server, and a code-signed installer |

## Credits and attribution

Models, used in demo mode through [OpenRouter](https://openrouter.ai):

- `deepseek/deepseek-v4.1-flash-1017` writes the text and also runs the review pass. A reviewer from a different model family has not been measured yet.
- `heygen/heygen-voice-1-turbo` produces the narration.

In clinical mode, Claude Haiku 5.5 on Amazon Bedrock (`us.anthropic.claude-haiku-5-5`) writes and reviews the text, and Amazon Polly (neural, voice Joanna for English) narrates it.

The server is built on [Axum](https://github.com/tokio-rs/axum), [Tokio](https://tokio.rs), [SQLx](https://github.com/launchbadge/sqlx) with SQLite, [reqwest](https://github.com/seanmonstar/reqwest), [Serde](https://serde.rs), [tracing](https://github.com/tokio-rs/tracing), [rust-embed](https://github.com/pyrossh/rust-embed) and [Argon2](https://github.com/RustCrypto/password-hashes). The web app uses [Leptos](https://leptos.dev) and [gloo](https://github.com/rustwasm/gloo), built with [Trunk](https://trunkrs.dev). The full dependency list with versions is in [Cargo.lock](Cargo.lock).

Knowledge base passages are written for this project, and each entry in [knowledge/entries](knowledge/entries) cites the published sources it draws on. The procedure illustrations and the logo are original work made for DentalClarity. All patient data in the repository and the demo is synthetic.

## How this was built

Built with Claude Code as a coding assistant for code generation, refactoring, tests and documentation drafts. Product scope, clinical boundaries, design direction and evaluation design are the author's.

## License

Apache License 2.0. See [LICENSE](LICENSE).

CDT procedure codes are referenced by number only. CDT descriptors are copyrighted by the American Dental Association and are not included in this repository.
