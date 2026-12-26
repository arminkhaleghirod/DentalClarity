//! The static demo's stand-in for the server (docs/STATIC_DEMO.md).
//!
//! It answers the app's API calls in the browser. What a model wrote or
//! spoke comes from recordings of a real run, in `demo/`; nothing is made up
//! here and nothing is generated. What the visitor does (creating a
//! presentation, confirming a note, editing text) is kept in local storage
//! and applied to the recordings in [`visit`].

pub mod client;
mod visit;

use crate::site;
use client::Method;
use dc_core::analytics::AnalyticsResponse;
use dc_core::api::{
    ApiError, PatientDetail, PatientListItem, PatientRow, SessionInfo, SessionState,
};
use dc_core::language;
use dc_core::mode::Mode;
use dc_core::present::{
    BlockChangeResponse, ConfirmNoteRequest, ExitPresentResponse, RevertBlockRequest,
    SENTENCE_OFFSETS_HEADER, StartPresentResponse, UpdateBlockRequest, VariantRequest,
};
use dc_core::presentation::{
    CreatePresentationRequest, CreatePresentationResponse, PresentationSummary, PresentationView,
    SectionVisibility,
};
use dc_core::qa::{AskRequest, AskResponse};
use gloo_net::Error;
use gloo_net::http::Request as Fetch;
use leptos::prelude::window;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use visit::{Asked, Recorded, Run, Saved, Visit};

/// The reading level every run was recorded at.
const RECORDED_LEVEL: &str = "standard";
const STORAGE_KEY: &str = "dentalclarity-demo";
const EDIT_NOTE: &str = "This demo has no server, so edited text is not run through the checks, translated or read aloud here. The full app does all three.";

/// `demo/practice.json`: the staff screens before anything is created.
#[derive(Debug, Deserialize)]
struct Practice {
    practice_name: String,
    dashboard: Vec<PatientRow>,
    patients: Vec<PatientListItem>,
    details: BTreeMap<String, PatientDetail>,
    /// By period in days.
    analytics: BTreeMap<String, AnalyticsResponse>,
}

/// An answer in the shape of an HTTP response.
pub struct Reply {
    status: u16,
    body: Value,
    headers: Vec<(&'static str, String)>,
    bytes: Vec<u8>,
}

/// Why a call has no answer: a refusal the server would also give, or a
/// recording that could not be loaded.
enum Stop {
    Refused(u16, &'static str, String),
    Network(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        Stop::Network(e)
    }
}

impl From<serde_json::Error> for Stop {
    fn from(e: serde_json::Error) -> Self {
        Stop::Network(e.into())
    }
}

type Answer = Result<Reply, Stop>;

fn refuse<T>(status: u16, code: &'static str, message: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Refused(status, code, message.into()))
}

fn not_found<T>(what: &str) -> Result<T, Stop> {
    refuse(404, "not_found", format!("{what} was not found."))
}

fn json(body: impl Serialize) -> Answer {
    Ok(Reply {
        status: 200,
        body: serde_json::to_value(body)?,
        headers: Vec::new(),
        bytes: Vec::new(),
    })
}

/// Answers one API request.
pub async fn answer(method: Method, target: &str, body: Value) -> Result<Reply, Error> {
    match route(method, target, body).await {
        Ok(reply) => Ok(reply),
        Err(Stop::Refused(status, code, message)) => Ok(Reply {
            status,
            body: serde_json::to_value(ApiError {
                code: code.into(),
                message,
            })?,
            headers: Vec::new(),
            bytes: Vec::new(),
        }),
        Err(Stop::Network(e)) => Err(e),
    }
}

async fn route(method: Method, target: &str, body: Value) -> Answer {
    use Method::{Get, Post, Put};
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let parts: Vec<String> = path
        .trim_start_matches("/api/")
        .split('/')
        .map(decode)
        .collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    match (method, parts.as_slice()) {
        (Get, ["session"]) => json(session().await?),
        // Signing out and starting a visit both begin the demo again.
        (Post, ["visit"] | ["auth", "logout"]) => {
            reset();
            json(session().await?)
        }
        (Post, ["session", "unlock"]) => {
            change(|visit| visit.presenting = None);
            json(session().await?)
        }
        (_, ["staff", rest @ ..]) => {
            if load().presenting.is_some() {
                return refuse(
                    423,
                    "locked",
                    "This session is locked while a patient is viewing a presentation.",
                );
            }
            staff(method, rest, query, body).await
        }
        (_, ["present", rest @ ..]) => present(method, rest, query, body).await,
        (Get | Post | Put | Method::Delete, _) => not_found("That address"),
    }
}

// Staff ------------------------------------------------------------------------

async fn session() -> Result<SessionInfo, Stop> {
    let practice = practice().await?;
    Ok(SessionInfo {
        mode: Mode::Demo,
        state: if load().presenting.is_some() {
            SessionState::Locked
        } else {
            SessionState::Visitor
        },
        practice_name: practice.practice_name.clone(),
        csrf_token: None,
        present_ended: false,
    })
}

async fn staff(method: Method, parts: &[&str], query: &str, body: Value) -> Answer {
    use Method::{Get, Post, Put};
    match (method, parts) {
        (Get, ["dashboard"]) => {
            let visit = load();
            let mut rows = practice().await?.dashboard.clone();
            for row in &mut rows {
                if let Some(saved) = visit.latest_for(&row.patient_key) {
                    row.status = saved.status(&*run(&row.patient_key).await?, now());
                    row.presentation_id = Some(saved.id.clone());
                }
            }
            json(rows)
        }
        (Get, ["patients"]) => {
            let wanted = param(query, "q").unwrap_or_default().trim().to_lowercase();
            let practice = practice().await?;
            let rows: Vec<_> = practice
                .patients
                .iter()
                .filter(|p| {
                    p.display_name.to_lowercase().contains(&wanted) || p.patient_key == wanted
                })
                .collect();
            json(rows)
        }
        (Get, ["patients", key]) => match practice().await?.details.get(*key) {
            Some(detail) => json(detail),
            None => not_found("That patient"),
        },
        (Get, ["analytics"]) => {
            let days = param(query, "days").unwrap_or_default();
            match practice().await?.analytics.get(&days) {
                Some(report) => json(report),
                None => not_found("That period"),
            }
        }
        (Get, ["jobs", id]) => {
            let saved = saved(visit::presentation_of_job(id))?;
            json(saved.job(&*run(&saved.patient_key).await?, now()))
        }
        (Get, ["presentations"]) => {
            let mut rows: Vec<PresentationSummary> = Vec::new();
            for saved in load().presentations.iter().rev() {
                rows.push(saved.summary(&*run(&saved.patient_key).await?, now()));
            }
            json(rows)
        }
        (Post, ["presentations"]) => create(serde_json::from_value(body)?).await,
        (_, ["presentations", id, rest @ ..]) => {
            let saved = saved(id)?;
            let run = run(&saved.patient_key).await?;
            match (method, rest) {
                // Every recorded run has one version.
                (Get, [] | ["versions", _]) => json(saved.presentation(&run, now())),
                (Get, ["versions"]) => json(saved.versions(&run)),
                (Get, ["questions"]) => json(saved.questions(&run)),
                (Put, ["blocks"]) => edit(&saved, &run, serde_json::from_value(body)?),
                (Post, ["blocks", "revert"]) => {
                    let request: RevertBlockRequest = serde_json::from_value(body)?;
                    let key = request.section_key;
                    changed(&saved.id, &run, &key, Vec::new(), |s| {
                        if let Some(fields) = s.edits.get_mut(&key) {
                            fields.remove(&request.field);
                            if fields.is_empty() {
                                s.edits.remove(&key);
                            }
                        }
                    })
                }
                (Post, ["confirm-note"]) => {
                    let request: ConfirmNoteRequest = serde_json::from_value(body)?;
                    let key = request.section_key;
                    changed(&saved.id, &run, &key, Vec::new(), |s| {
                        s.confirmed.insert((key.clone(), request.field));
                    })
                }
                (Post, ["sections", key, "release"]) => {
                    match saved.section(&run, key) {
                        Some(s) if s.can_release => {}
                        Some(s) if s.visibility == SectionVisibility::Ready => {
                            return refuse(
                                409,
                                "already_ready",
                                "This section is already ready for patients.",
                            );
                        }
                        _ => {
                            return refuse(
                                409,
                                "release_blocked",
                                "This section cannot be released in the demo.",
                            );
                        }
                    }
                    changed(&saved.id, &run, key, Vec::new(), |s| {
                        s.released.insert((*key).to_owned());
                    })
                }
                (Post, ["sections", _, "regenerate"]) => refuse(
                    503,
                    "recorded_demo",
                    "Writing a section again needs a model, so it is not part of this recorded demo.",
                ),
                (Post, ["present"]) => {
                    change(|visit| {
                        visit.presenting = Some(saved.id.clone());
                        if let Some(s) = visit.find_mut(&saved.id) {
                            s.showings += 1;
                        }
                    });
                    json(StartPresentResponse {
                        present_path: site::path("/present"),
                    })
                }
                _ => not_found("That address"),
            }
        }
        _ => not_found("That address"),
    }
}

async fn create(request: CreatePresentationRequest) -> Answer {
    let known = practice().await?.details.contains_key(&request.patient_key);
    if !known || run(&request.patient_key).await?.plan_key != request.plan_key {
        return not_found("That treatment plan");
    }
    let language = language::find(&request.language).map_or(language::SOURCE_LANGUAGE, |l| l.tag);
    let at = String::from(js_sys::Date::new_0().to_iso_string());
    let id = change(|visit| {
        visit
            .create(&request.patient_key, language, &at, now())
            .id
            .clone()
    });
    json(CreatePresentationResponse {
        job_id: visit::job_id(&id),
        presentation_id: id,
    })
}

fn edit(saved: &Saved, run: &Run, request: UpdateBlockRequest) -> Answer {
    let key = request.section_key;
    let known = saved
        .section(run, &key)
        .is_some_and(|s| s.blocks.iter().any(|b| b.field == request.field));
    if !known {
        return not_found("That part of the presentation");
    }
    let sentences = match visit::clean_edit(&request.sentences) {
        Ok(sentences) => sentences,
        Err(message) => return refuse(422, "invalid_edit", message),
    };
    changed(&saved.id, run, &key, vec![EDIT_NOTE.into()], |s| {
        s.edits
            .entry(key.clone())
            .or_default()
            .insert(request.field, sentences);
    })
}

/// Stores a change to one section and answers with the section as it is now.
fn changed(
    id: &str,
    run: &Run,
    section_key: &str,
    warnings: Vec<String>,
    apply: impl FnOnce(&mut Saved),
) -> Answer {
    let section = change(|visit| {
        let saved = visit.find_mut(id)?;
        apply(saved);
        saved.section(run, section_key)
    });
    match section {
        Some(section) => json(BlockChangeResponse { warnings, section }),
        None => not_found("That section"),
    }
}

// Present ----------------------------------------------------------------------

async fn present(method: Method, parts: &[&str], query: &str, body: Value) -> Answer {
    use Method::{Get, Post};
    let Some(saved) = load().presenting.and_then(|id| saved(&id).ok()) else {
        return refuse(
            401,
            "present_ended",
            "This presentation has ended. Ask your dental team to open it again.",
        );
    };
    let patient = saved.patient_key.as_str();
    match (method, parts) {
        (Get, ["content"]) => {
            let language = param(query, "language").unwrap_or_else(|| saved.language.clone());
            let level = param(query, "level").unwrap_or_else(|| RECORDED_LEVEL.into());
            view(&saved, &language, &level).await
        }
        (Post, ["variant"]) => {
            let wanted: VariantRequest = serde_json::from_value(body)?;
            view(&saved, &wanted.language, &wanted.reading_level.to_string()).await
        }
        (Get, ["narration"]) => narration(patient, &param(query, "keys").unwrap_or_default()).await,
        (Post, ["analytics"]) => json(()),
        (Get, ["qa"]) => json(saved.conversation(&*run(patient).await?)),
        (Get, ["qa", "examples"]) => {
            let run = run(patient).await?;
            let examples: Vec<_> = run.conversation.turns.iter().map(|t| &t.question).collect();
            json(examples)
        }
        (Post, ["qa"]) => {
            let AskRequest { question } = serde_json::from_value(body)?;
            let run = run(patient).await?;
            let recorded = run
                .conversation
                .turns
                .iter()
                .position(|t| t.question == question);
            let Some(index) = recorded else {
                return refuse(
                    422,
                    "recorded_demo",
                    "Only the example questions have recorded answers.",
                );
            };
            let asked = Asked {
                index,
                asked_at: String::from(js_sys::Date::new_0().to_iso_string()),
                showing: saved.showings,
            };
            let conversation = change(|visit| {
                let saved = visit.find_mut(&saved.id)?;
                saved.asked.push(asked);
                Some(saved.conversation(&run))
            });
            match conversation {
                Some(mut c) if !c.turns.is_empty() => json(AskResponse {
                    turn: c.turns.remove(c.turns.len() - 1),
                    questions_left: c.questions_left,
                }),
                _ => not_found("That presentation"),
            }
        }
        (Post, ["exit"]) => {
            change(|visit| visit.presenting = None);
            json(ExitPresentResponse {
                staff_path: site::path(&format!("/presentations/{}", saved.id)),
                csrf_token: String::new(),
            })
        }
        _ => not_found("That address"),
    }
}

async fn view(saved: &Saved, language: &str, level: &str) -> Answer {
    let run = run(&saved.patient_key).await?;
    let source = recorded(
        &saved.patient_key,
        language::SOURCE_LANGUAGE,
        RECORDED_LEVEL,
    )
    .await?;
    // Some languages were recorded at one level only; the screens say so.
    let name = format!("{language}-{level}");
    let level = if run.views.contains(&name) {
        level
    } else {
        RECORDED_LEVEL
    };
    let wanted = recorded(&saved.patient_key, language, level).await?;
    json(saved.patient_view(&run, &source, &wanted))
}

/// A recorded clip for the sentences `keys` name. Each key is
/// `<clip>.<sentence>`, and a request is always one whole clip.
async fn narration(patient: &str, keys: &str) -> Answer {
    let clip = keys.split('.').next().unwrap_or_default();
    let offsets = CLIPS.with(|c| c.borrow().get(clip).cloned());
    let Some(offsets) = offsets.filter(|_| !clip.is_empty()) else {
        return refuse(
            404,
            "audio_not_found",
            "This text has no recorded narration.",
        );
    };
    let address = site::path(&format!("/demo/{patient}/audio/{clip}.mp3"));
    let response = Fetch::get(&address).send().await?;
    if !response.ok() {
        return refuse(
            response.status(),
            "audio_not_found",
            "The recording could not be loaded.",
        );
    }
    let starts: Vec<String> = offsets.iter().map(ToString::to_string).collect();
    Ok(Reply {
        status: 200,
        body: Value::Null,
        headers: vec![
            (SENTENCE_OFFSETS_HEADER, starts.join(",")),
            ("content-type", "audio/mpeg".into()),
        ],
        bytes: response.binary().await?,
    })
}

// Recordings -------------------------------------------------------------------

thread_local! {
    /// Parsed recordings by address, so each is fetched once per page load.
    static FILES: RefCell<HashMap<String, Rc<dyn Any>>> = RefCell::new(HashMap::new());
    /// Sentence starts of every clip in the views loaded so far.
    static CLIPS: RefCell<HashMap<String, Vec<u32>>> = RefCell::new(HashMap::new());
}

async fn file<T: DeserializeOwned + 'static>(name: &str) -> Result<Rc<T>, Stop> {
    let cached = FILES.with(|f| f.borrow().get(name).cloned());
    if let Some(found) = cached.and_then(|f| f.downcast::<T>().ok()) {
        return Ok(found);
    }
    let response = Fetch::get(&site::path(&format!("/demo/{name}")))
        .send()
        .await?;
    if !response.ok() {
        return not_found("That recording");
    }
    let parsed = Rc::new(response.json::<T>().await?);
    FILES.with(|f| f.borrow_mut().insert(name.to_owned(), parsed.clone()));
    Ok(parsed)
}

async fn practice() -> Result<Rc<Practice>, Stop> {
    file("practice.json").await
}

async fn run(patient: &str) -> Result<Rc<Run>, Stop> {
    file(&format!("{patient}/run.json")).await
}

async fn recorded(patient: &str, language: &str, level: &str) -> Result<Rc<Recorded>, Stop> {
    let recorded: Rc<Recorded> = file(&format!("{patient}/{language}-{level}.json")).await?;
    CLIPS.with(|c| {
        c.borrow_mut()
            .extend(recorded.clips.iter().map(|(k, v)| (k.clone(), v.clone())));
    });
    Ok(recorded)
}

/// The recorded booklet PDF for the presentation on screen.
pub fn booklet_href(p: &PresentationView) -> Result<String, &'static str> {
    let state = visit::booklet_state(p)?;
    Ok(site::path(&format!(
        "/demo/{}/booklet-{}-{state}.pdf",
        p.patient_key, p.language
    )))
}

// Browser state ------------------------------------------------------------------

thread_local! {
    /// The visit when the browser refuses local storage. It then lasts until
    /// the page is loaded again.
    static MEMORY: RefCell<Visit> = RefCell::new(Visit::default());
}

fn load() -> Visit {
    window()
        .local_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item(STORAGE_KEY).ok().flatten())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| MEMORY.with(|m| m.borrow().clone()))
}

fn store(visit: &Visit) {
    MEMORY.with(|m| *m.borrow_mut() = visit.clone());
    if let (Ok(Some(storage)), Ok(text)) = (window().local_storage(), serde_json::to_string(visit))
    {
        let _ = storage.set_item(STORAGE_KEY, &text);
    }
}

fn change<T>(apply: impl FnOnce(&mut Visit) -> T) -> T {
    let mut visit = load();
    let result = apply(&mut visit);
    store(&visit);
    result
}

/// Forgets everything the visitor did.
pub fn reset() {
    store(&Visit::default());
}

fn saved(id: &str) -> Result<Saved, Stop> {
    match load().find(id) {
        Some(saved) => Ok(saved.clone()),
        None => refuse(
            404,
            "presentation_not_found",
            "This presentation is not in this browser. The demo keeps presentations in the browser that created them.",
        ),
    }
}

fn now() -> f64 {
    js_sys::Date::now()
}

fn decode(part: &str) -> String {
    js_sys::decode_uri_component(part).map_or_else(|_| part.to_owned(), String::from)
}

fn param(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| decode(v))
}
