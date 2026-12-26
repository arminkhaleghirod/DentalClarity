//! One visitor's demo: which recorded presentations they created and what
//! they changed, and how that applies to the recordings. Nothing here talks
//! to the browser, so it is tested natively against the files in `demo/`.

use dc_core::api::PresentationStatus;
use dc_core::language::SOURCE_LANGUAGE;
use dc_core::present::{PatientBlock, PatientSection, PatientSentence, PatientView, VariantState};
use dc_core::presentation::{
    BlockSource, JobState, JobStatus, PresentationSummary, PresentationView, SectionStage,
    SectionView, SectionVisibility,
};
use dc_core::qa::{QaConversation, StaffQaTurn, StaffQuestions};
use dc_core::versions::VersionSummary;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// `demo/<patient>/run.json`: one recorded run and the staff side of it.
#[derive(Debug, Clone, Deserialize)]
pub struct Run {
    pub plan_key: String,
    /// Recorded patient views, as `<language>-<level>`.
    pub views: Vec<String>,
    /// The job each time its progress changed, oldest first. The last frame
    /// is the finished job.
    pub frames: Vec<JobStatus>,
    pub presentation: PresentationView,
    pub versions: Vec<VersionSummary>,
    /// Held sections that could be released, as they came back.
    pub released: BTreeMap<String, SectionView>,
    /// The recorded example questions with their answers.
    pub conversation: QaConversation,
    /// The same questions as staff see them.
    pub questions: StaffQuestions,
}

/// `demo/<patient>/<language>-<level>.json`: the patient screens in one
/// language and reading level, with every releasable section released and no
/// clinical note text confirmed.
#[derive(Debug, Clone, Deserialize)]
pub struct Recorded {
    pub view: PatientView,
    /// Sections that read differently once their note text is confirmed.
    pub confirmed: BTreeMap<String, PatientSection>,
    /// Start of each sentence in the narration clips, in milliseconds. An
    /// `audio_key` is `<clip>.<sentence>`, or empty when not recorded.
    pub clips: BTreeMap<String, Vec<u32>>,
}

/// A recorded question the visitor asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    /// Index in the recorded conversation.
    pub index: usize,
    pub asked_at: String,
    /// Which showing it was asked in, counted from 1.
    pub showing: u32,
}

/// One presentation the visitor created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub patient_key: String,
    pub language: String,
    /// RFC 3339, UTC.
    pub created_at: String,
    pub created_ms: f64,
    #[serde(default)]
    pub released: BTreeSet<String>,
    /// (section key, block field)
    #[serde(default)]
    pub confirmed: BTreeSet<(String, String)>,
    /// Staff text by section key and block field.
    #[serde(default)]
    pub edits: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub asked: Vec<Asked>,
    /// Times Present was started.
    #[serde(default)]
    pub showings: u32,
}

/// Everything the browser keeps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    /// Oldest first.
    pub presentations: Vec<Saved>,
    /// The presentation on the patient screens, which locks the staff ones.
    pub presenting: Option<String>,
}

/// Shown when a release would need the checks run on edited text.
const EDITED_BLOCKER: &str = "This demo has no server to check edited text. Revert the edit to release the recorded text, or run the full app.";

impl Visit {
    pub fn find(&self, id: &str) -> Option<&Saved> {
        self.presentations.iter().find(|p| p.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Saved> {
        self.presentations.iter_mut().find(|p| p.id == id)
    }

    pub fn latest_for(&self, patient_key: &str) -> Option<&Saved> {
        self.presentations
            .iter()
            .rev()
            .find(|p| p.patient_key == patient_key)
    }

    /// Adds a presentation. Ids count up per patient, so a deep link to the
    /// first one works for everyone who created it.
    pub fn create(&mut self, patient_key: &str, language: &str, at: &str, ms: f64) -> &Saved {
        let n = self
            .presentations
            .iter()
            .filter(|p| p.patient_key == patient_key)
            .count()
            + 1;
        self.presentations.push(Saved {
            id: format!("{patient_key}-{n}"),
            patient_key: patient_key.to_owned(),
            language: language.to_owned(),
            created_at: at.to_owned(),
            created_ms: ms,
            released: BTreeSet::new(),
            confirmed: BTreeSet::new(),
            edits: BTreeMap::new(),
            asked: Vec::new(),
            showings: 0,
        });
        self.presentations.last().expect("just pushed")
    }
}

/// The id of a presentation's only job.
pub fn job_id(presentation_id: &str) -> String {
    format!("{presentation_id}.job")
}

pub fn presentation_of_job(job_id: &str) -> &str {
    job_id.strip_suffix(".job").unwrap_or(job_id)
}

impl Saved {
    /// The job as it stood this long after it was started, at the pace of
    /// the recorded run.
    pub fn job(&self, run: &Run, now_ms: f64) -> JobStatus {
        let elapsed = (now_ms - self.created_ms).max(0.0) as u64;
        let last = run.frames.len() - 1;
        let at = run
            .frames
            .iter()
            .rposition(|f| f.elapsed_ms <= elapsed)
            .unwrap_or(0);
        let mut job = run.frames[at].clone();
        job.job_id = job_id(&self.id);
        job.presentation_id = self.id.clone();
        if at < last {
            job.elapsed_ms = elapsed;
            return job;
        }
        for section in &mut job.sections {
            if self.released.contains(&section.key) {
                section.stage = SectionStage::Passed;
            }
        }
        if job.sections.iter().all(|s| s.stage == SectionStage::Passed) {
            job.state = JobState::Succeeded;
        }
        job
    }

    pub fn status(&self, run: &Run, now_ms: f64) -> PresentationStatus {
        match self.job(run, now_ms).state {
            JobState::Queued | JobState::Running => PresentationStatus::Generating,
            JobState::Succeeded => PresentationStatus::Ready,
            JobState::NeedsReview | JobState::Failed => PresentationStatus::NeedsReview,
        }
    }

    pub fn summary(&self, run: &Run, now_ms: f64) -> PresentationSummary {
        let job = self.job(run, now_ms);
        PresentationSummary {
            id: self.id.clone(),
            patient_key: self.patient_key.clone(),
            patient_display_name: run.presentation.patient_display_name.clone(),
            plan_name: run.presentation.plan_name.clone(),
            version: run.presentation.version,
            created_at: self.created_at.clone(),
            job_state: job.state,
            sections_ready: job
                .sections
                .iter()
                .filter(|s| s.stage == SectionStage::Passed)
                .count() as u32,
            sections_total: job.sections.len() as u32,
        }
    }

    pub fn presentation(&self, run: &Run, now_ms: f64) -> PresentationView {
        let job = self.job(run, now_ms);
        let sections = if job.state.is_finished() {
            run.presentation
                .sections
                .iter()
                .filter_map(|s| self.section(run, &s.key))
                .collect()
        } else {
            Vec::new()
        };
        PresentationView {
            id: self.id.clone(),
            language: self.language.clone(),
            created_at: self.created_at.clone(),
            version_created_at: self.created_at.clone(),
            job_id: job.job_id,
            job_state: job.state,
            sections,
            ..run.presentation.clone()
        }
    }

    pub fn versions(&self, run: &Run) -> Vec<VersionSummary> {
        run.versions
            .iter()
            .map(|v| VersionSummary {
                created_at: self.created_at.clone(),
                presented: self.showings > 0,
                exported: false,
                ..v.clone()
            })
            .collect()
    }

    fn edit(&self, section_key: &str, field: &str) -> Option<&Vec<String>> {
        self.edits.get(section_key)?.get(field)
    }

    /// One section as staff see it, with the visitor's changes applied.
    pub fn section(&self, run: &Run, key: &str) -> Option<SectionView> {
        let mut section = run
            .released
            .get(key)
            .filter(|_| self.released.contains(key))
            .or_else(|| run.presentation.sections.iter().find(|s| s.key == key))?
            .clone();
        let mut edited = false;
        for block in &mut section.blocks {
            if let Some(sentences) = self.edit(key, &block.field) {
                block.sentences = sentences.clone();
                block.source = BlockSource::StaffEdit;
                block.needs_confirmation = false;
                edited = true;
            } else if self
                .confirmed
                .contains(&(key.to_owned(), block.field.clone()))
            {
                block.needs_confirmation = false;
            }
        }
        if edited && section.can_release {
            section.can_release = false;
            section.release_blockers = vec![EDITED_BLOCKER.into()];
        }
        Some(section)
    }

    /// The patient screens in the language and level of `wanted`. `source`
    /// is the recording of the approved English text, which stands in for an
    /// edited section in every other language and level, as in the app.
    pub fn patient_view(&self, run: &Run, source: &Recorded, wanted: &Recorded) -> PatientView {
        let is_source = wanted.view.language == SOURCE_LANGUAGE
            && wanted.view.reading_level == source.view.reading_level;
        let sections = run
            .presentation
            .sections
            .iter()
            .filter_map(|s| self.section(run, &s.key))
            .filter(|s| s.visibility == SectionVisibility::Ready)
            .filter_map(|staff| {
                let recorded = self.recorded_section(&staff, wanted)?;
                if !self.edits.contains_key(&staff.key) {
                    return Some(recorded.clone());
                }
                let mut section = self.recorded_section(&staff, source)?.clone();
                section.blocks = edited_blocks(&staff, &section.blocks);
                if !is_source {
                    section.variant = VariantState::Unavailable;
                }
                Some(section)
            })
            .collect();
        PatientView {
            sections,
            ..wanted.view.clone()
        }
    }

    fn recorded_section<'a>(
        &self,
        staff: &SectionView,
        recorded: &'a Recorded,
    ) -> Option<&'a PatientSection> {
        let confirmed = !staff.blocks.iter().any(|b| b.needs_confirmation);
        recorded
            .confirmed
            .get(&staff.key)
            .filter(|_| confirmed)
            .or_else(|| recorded.view.sections.iter().find(|s| s.key == staff.key))
    }

    /// The conversation of the current showing.
    pub fn conversation(&self, run: &Run) -> QaConversation {
        let turns: Vec<_> = self
            .asked
            .iter()
            .filter(|a| a.showing == self.showings)
            .filter_map(|a| {
                let mut turn = run.conversation.turns.get(a.index)?.clone();
                turn.asked_at = a.asked_at.clone();
                Some(turn)
            })
            .collect();
        QaConversation {
            questions_left: dc_core::qa::QUESTIONS_PER_SESSION.saturating_sub(turns.len() as u32),
            turns,
            ..run.conversation.clone()
        }
    }

    /// Every question asked, as staff see them.
    pub fn questions(&self, run: &Run) -> StaffQuestions {
        let mut showings: Vec<u32> = self.asked.iter().map(|a| a.showing).collect();
        showings.dedup();
        let turns: Vec<StaffQaTurn> = self
            .asked
            .iter()
            .filter_map(|a| {
                let mut turn = run.questions.turns.get(a.index)?.clone();
                turn.asked_at = a.asked_at.clone();
                turn.session = showings.iter().position(|s| *s == a.showing)? as u32 + 1;
                Some(turn)
            })
            .collect();
        StaffQuestions {
            presentation_id: self.id.clone(),
            urgent: turns.iter().any(|t| t.urgent),
            turns,
        }
    }
}

/// The blocks patients see in a section with staff edits, in the order of
/// the editor. Edited text has no narration.
fn edited_blocks(staff: &SectionView, recorded: &[PatientBlock]) -> Vec<PatientBlock> {
    staff
        .blocks
        .iter()
        .filter_map(|block| {
            let shown = recorded.iter().find(|b| b.field == block.field);
            if block.source != BlockSource::StaffEdit {
                return shown.cloned();
            }
            Some(PatientBlock {
                field: block.field.clone(),
                heading: block.heading.clone(),
                sentences: block
                    .sentences
                    .iter()
                    .map(|text| PatientSentence {
                        text: text.clone(),
                        audio_key: String::new(),
                    })
                    .collect(),
                source: BlockSource::StaffEdit,
            })
        })
        .collect()
}

/// Which recorded booklet matches the presentation as staff see it:
/// `unconfirmed` or `confirmed`, for its clinical note text. Booklets were
/// recorded with every releasable section released and no edits.
pub fn booklet_state(p: &PresentationView) -> Result<&'static str, &'static str> {
    if p.sections.iter().any(|s| s.can_release) {
        return Err(
            "The recorded booklet includes the held section. Release it to patients first, then export.",
        );
    }
    let blocks = || p.sections.iter().flat_map(|s| &s.blocks);
    if blocks().any(|b| b.source == BlockSource::StaffEdit) {
        return Err(
            "The recorded booklet does not have your edits. Revert them to export it. The full app makes a new booklet each time.",
        );
    }
    let notes = || blocks().filter(|b| b.source == BlockSource::ClinicalNote);
    match notes().filter(|b| b.needs_confirmation).count() {
        0 if notes().count() > 0 => Ok("confirmed"),
        n if n == notes().count() => Ok("unconfirmed"),
        _ => Err(
            "The booklet was recorded before and after all clinical note text was confirmed. Confirm the rest to export it.",
        ),
    }
}

/// Longest block and sentence an edit may have, as on the server.
const MAX_EDIT_SENTENCES: usize = 12;
const MAX_EDIT_SENTENCE_CHARS: usize = 400;
const MAX_EDIT_BLOCK_CHARS: usize = 2000;

/// Trims each sentence and applies the server's limits on edits.
pub fn clean_edit(sentences: &[String]) -> Result<Vec<String>, String> {
    let cleaned: Vec<String> = sentences.iter().map(|s| s.trim().to_owned()).collect();
    if cleaned.is_empty() || cleaned.len() > MAX_EDIT_SENTENCES {
        return Err(format!("Write 1 to {MAX_EDIT_SENTENCES} sentences."));
    }
    for (i, s) in cleaned.iter().enumerate() {
        if !(1..=MAX_EDIT_SENTENCE_CHARS).contains(&s.chars().count()) {
            return Err(format!(
                "Sentence {} must be 1 to {MAX_EDIT_SENTENCE_CHARS} characters.",
                i + 1
            ));
        }
    }
    if cleaned.iter().map(|s| s.chars().count()).sum::<usize>() > MAX_EDIT_BLOCK_CHARS {
        return Err(format!(
            "A block can hold up to {MAX_EDIT_BLOCK_CHARS} characters."
        ));
    }
    Ok(cleaned)
}

/// Runs against the committed recordings, so a recording the app cannot
/// read or that lacks a file fails here and not in a visitor's browser.
#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use std::path::{Path, PathBuf};

    fn demo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("demo")
    }

    fn read<T: DeserializeOwned>(path: &Path) -> T {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
    }

    fn patients() -> Vec<(String, PathBuf, Run)> {
        let mut found: Vec<_> = std::fs::read_dir(demo())
            .expect("demo folder")
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_dir())
            .map(|dir| {
                let key = dir.file_name().unwrap().to_str().unwrap().to_owned();
                let run = read(&dir.join("run.json"));
                (key, dir, run)
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(!found.is_empty());
        found
    }

    fn started(key: &str) -> Visit {
        let mut visit = Visit::default();
        visit.create(key, "en", "2026-12-25T00:00:00Z", 1_000.0);
        visit
    }

    const LATER: f64 = 1e12;

    #[test]
    fn every_recording_is_complete() {
        let practice: serde_json::Value = read(&demo().join("practice.json"));
        let runs = patients();
        assert_eq!(practice["details"].as_object().unwrap().len(), runs.len());
        for (key, dir, run) in &runs {
            assert!(run.frames.last().unwrap().state.is_finished(), "{key}");
            assert!(!run.conversation.turns.is_empty(), "{key}");
            assert_eq!(run.conversation.turns.len(), run.questions.turns.len());
            for name in &run.views {
                let recorded: Recorded = read(&dir.join(format!("{name}.json")));
                assert!(!recorded.view.pending(), "{key}/{name}");
                let sections = recorded.view.sections.iter();
                for block in sections
                    .chain(recorded.confirmed.values())
                    .flat_map(|s| &s.blocks)
                {
                    for part in block
                        .sentences
                        .chunks(dc_core::present::MAX_NARRATION_SENTENCES)
                    {
                        if part[0].audio_key.is_empty() {
                            continue;
                        }
                        let clip = part[0].audio_key.split('.').next().unwrap();
                        assert_eq!(recorded.clips[clip].len(), part.len(), "{key}/{name}");
                        assert!(dir.join(format!("audio/{clip}.mp3")).is_file(), "{clip}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_booklet_was_recorded_for_every_language_and_state() {
        for (key, dir, run) in patients() {
            let mut visit = started(&key);
            let saved = visit.find_mut(&format!("{key}-1")).unwrap();
            saved.released = run.released.keys().cloned().collect();
            for confirm in [false, true] {
                if confirm {
                    for s in &run.presentation.sections {
                        for b in s.blocks.iter().filter(|b| b.needs_confirmation) {
                            saved.confirmed.insert((s.key.clone(), b.field.clone()));
                        }
                    }
                }
                let state = booklet_state(&saved.presentation(&run, LATER)).unwrap();
                for l in dc_core::language::LANGUAGES {
                    let name = format!("booklet-{}-{state}.pdf", l.tag);
                    assert!(dir.join(&name).is_file(), "{key}/{name}");
                }
            }
        }
    }

    #[test]
    fn a_run_replays_at_its_recorded_pace() {
        let (key, _, run) = patients().remove(0);
        let visit = started(&key);
        let saved = visit.find(&format!("{key}-1")).unwrap();
        assert!(!saved.job(&run, 1_000.0).state.is_finished());
        assert!(saved.presentation(&run, 1_000.0).sections.is_empty());
        let took = run.frames.last().unwrap().elapsed_ms as f64;
        assert!(!saved.job(&run, took + 900.0).state.is_finished());
        let done = saved.job(&run, took + 1_000.0);
        assert!(done.state.is_finished());
        assert_eq!(done.elapsed_ms as f64, took);
        assert_eq!(
            saved.presentation(&run, LATER).sections.len(),
            run.presentation.sections.len()
        );
    }

    #[test]
    fn note_text_reaches_patients_only_once_confirmed() {
        let mut checked = 0;
        for (key, dir, run) in patients() {
            let source: Recorded = read(&dir.join("en-standard.json"));
            let mut visit = started(&key);
            let saved = visit.find_mut(&format!("{key}-1")).unwrap();
            let notes: Vec<(String, String)> = run
                .presentation
                .sections
                .iter()
                .filter(|s| s.visibility == SectionVisibility::Ready)
                .flat_map(|s| s.blocks.iter().map(|b| (s.key.clone(), b)))
                .filter(|(_, b)| b.needs_confirmation)
                .map(|(k, b)| (k, b.field.clone()))
                .collect();
            let from_note = |view: &PatientView, key: &str| {
                view.sections
                    .iter()
                    .find(|s| s.key == key)
                    .unwrap()
                    .blocks
                    .iter()
                    .any(|b| b.source == BlockSource::ClinicalNote)
            };
            for (section, field) in notes {
                assert!(!from_note(
                    &saved.patient_view(&run, &source, &source),
                    &section
                ));
                saved.confirmed.insert((section.clone(), field));
                assert!(from_note(
                    &saved.patient_view(&run, &source, &source),
                    &section
                ));
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn edited_text_is_shown_unnarrated_and_never_as_a_translation() {
        let (key, dir, run) = patients().remove(0);
        let source: Recorded = read(&dir.join("en-standard.json"));
        let spanish: Recorded = read(&dir.join("es-standard.json"));
        let mut visit = started(&key);
        let saved = visit.find_mut(&format!("{key}-1")).unwrap();
        let staff = run
            .presentation
            .sections
            .iter()
            .find(|s| s.visibility == SectionVisibility::Ready)
            .unwrap();
        let field = staff.blocks[0].field.clone();
        saved
            .edits
            .entry(staff.key.clone())
            .or_default()
            .insert(field.clone(), vec!["Edited here.".into()]);
        for (recorded, variant) in [
            (&source, VariantState::Ready),
            (&spanish, VariantState::Unavailable),
        ] {
            let view = saved.patient_view(&run, &source, recorded);
            let section = view.sections.iter().find(|s| s.key == staff.key).unwrap();
            assert_eq!(section.variant, variant);
            let block = section.blocks.iter().find(|b| b.field == field).unwrap();
            assert_eq!(block.sentences[0].text, "Edited here.");
            assert!(block.sentences[0].audio_key.is_empty());
        }
        assert!(booklet_state(&saved.presentation(&run, LATER)).is_err());
    }

    #[test]
    fn questions_belong_to_their_showing() {
        let (key, _, run) = patients().remove(0);
        let mut visit = started(&key);
        let saved = visit.find_mut(&format!("{key}-1")).unwrap();
        for showing in [1, 3] {
            saved.showings = showing;
            saved.asked.push(Asked {
                index: 0,
                asked_at: "2026-12-25T00:00:00Z".into(),
                showing,
            });
        }
        assert_eq!(saved.conversation(&run).turns.len(), 1);
        let staff = saved.questions(&run);
        assert_eq!(
            staff.turns.iter().map(|t| t.session).collect::<Vec<_>>(),
            [1, 2]
        );
    }

    #[test]
    fn edits_keep_the_server_limits() {
        assert_eq!(clean_edit(&["  Fine.  ".into()]).unwrap(), ["Fine."]);
        assert!(clean_edit(&[]).is_err());
        assert!(clean_edit(&["x".repeat(401)]).is_err());
        assert!(clean_edit(&vec!["x".repeat(400); 6]).is_err());
    }
}
