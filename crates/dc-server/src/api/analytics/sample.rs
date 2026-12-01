//! Made-up activity for the public demo's analytics screen (DECISIONS E39).
//!
//! It stands for a small practice's last 90 days: a few presentations each
//! weekday, fewer on Saturdays and none on Sundays, using the patients of the
//! synthetic practice. Each day's activity comes from a generator seeded with
//! that day's date, so every load on the same day shows the same figures, a
//! past day never changes, and a shorter period is a subset of a longer one.
//! Nothing is written to the database. Only demo mode calls this module.

use super::Activity;
use dc_core::analytics::{LanguageStats, PresentScreen, PresentedRow};
use dc_core::content::ReadingLevel;
use dc_pms::PatientSummary;
use time::{OffsetDateTime, Weekday};

const DAY_S: i64 = 86_400;

/// Prefix of the ids of sample presentations. Real ids are 32 hex digits,
/// so the two never collide.
const ID_PREFIX: &str = "sample-";

/// The first appointment of the day and the latest a showing may end, in
/// seconds after midnight UTC. 15:30 to 23:55 UTC is a working day in North
/// American time zones, and it keeps every event inside its UTC day.
const DAY_START_S: i64 = 15 * 3600 + 1800;
const DAY_END_S: i64 = 23 * 3600 + 55 * 60;

/// Typical share of a showing spent on each screen, in screen order.
/// Procedures and costs hold patients longest.
const SCREEN_WEIGHTS: [f64; 5] = [0.11, 0.16, 0.31, 0.29, 0.13];

/// Chance that a showing opens each screen. At a glance is the first
/// screen, so every showing opens it.
const SCREEN_OPEN: [f64; 5] = [1.0, 0.93, 0.97, 0.95, 0.84];

/// Adds the sample activity of the `days`-day period ending now to
/// `activity`. Returns false, adding nothing, when there are no patients to
/// name.
pub(super) fn add(
    activity: &mut Activity,
    patients: &[PatientSummary],
    now_ms: i64,
    days: u32,
) -> bool {
    if patients.is_empty() {
        return false;
    }
    let today = now_ms.div_euclid(DAY_S * 1000);
    // Whole days before today only: nothing appears at a time still to come
    // today, and every event stays inside the period whatever the hour.
    for back in 1..i64::from(days) {
        let day = today - back;
        for (index, made) in day_activity(day, patients).into_iter().enumerate() {
            merge(activity, day, index, &made);
        }
    }
    true
}

/// How a sample presentation's generation job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ready,
    NeedsReview,
    Failed,
}

/// One sample presentation and its showings.
#[derive(Debug, Clone)]
struct Made {
    name: String,
    language: String,
    level: ReadingLevel,
    outcome: Outcome,
    write_seconds: f64,
    sections_passed: u32,
    sections_held: u32,
    cost_usd: f64,
    staff_edits: u32,
    notes_confirmed: u32,
    showings: Vec<Showing>,
}

/// One time a sample presentation was shown in Present mode.
#[derive(Debug, Clone)]
struct Showing {
    /// Seconds after midnight UTC when the showing ended.
    end_s: i64,
    seconds: [u64; 5],
    opened: [bool; 5],
    plays: [u32; 5],
    questions: u32,
}

impl Showing {
    fn total(&self) -> u64 {
        self.seconds.iter().sum()
    }
}

fn merge(activity: &mut Activity, day: i64, index: usize, made: &Made) {
    let g = &mut activity.generation;
    g.presentations += 1;
    match made.outcome {
        Outcome::Ready => g.succeeded += 1,
        Outcome::NeedsReview => g.needs_review += 1,
        Outcome::Failed => g.failed += 1,
    }
    g.sections_passed += made.sections_passed;
    g.sections_held += made.sections_held;
    g.cost_usd += made.cost_usd;
    g.staff_edits += made.staff_edits;
    g.notes_confirmed += made.notes_confirmed;
    activity.write_seconds.push(made.write_seconds);

    let shown = u32::try_from(made.showings.len()).unwrap_or(u32::MAX);
    match activity
        .languages
        .iter_mut()
        .find(|l| l.language == made.language && l.reading_level == made.level)
    {
        Some(row) => {
            row.presentations += 1;
            row.showings += shown;
        }
        None => activity.languages.push(LanguageStats {
            language: made.language.clone(),
            reading_level: made.level,
            presentations: 1,
            showings: shown,
        }),
    }

    let Some(last) = made.showings.last() else {
        return;
    };
    let mut opened = [false; 5];
    let (mut seconds, mut plays) = (0, 0);
    for showing in &made.showings {
        let p = &mut activity.present;
        p.sessions += 1;
        p.seconds += showing.total();
        p.questions += showing.questions;
        p.narration_plays += showing.plays.iter().sum::<u32>();
        activity.showing_seconds.push(showing.total() as f64);
        for screen in &mut activity.screens {
            let k = screen_index(screen.screen);
            screen.seconds += showing.seconds[k];
            screen.sessions += u32::from(showing.opened[k]);
            screen.narration_plays += showing.plays[k];
            opened[k] |= showing.opened[k];
        }
        seconds += showing.total();
        plays += showing.plays.iter().sum::<u32>();
    }
    activity.present.presentations += 1;
    activity.presented.push(PresentedRow {
        presentation_id: format!("{ID_PREFIX}{day}-{index}"),
        patient_display_name: made.name.clone(),
        last_presented_at: rfc3339(day * DAY_S + last.end_s),
        sessions: shown,
        seconds,
        screens_viewed: opened.iter().map(|&o| u32::from(o)).sum(),
        narration_plays: plays,
        sample: true,
    });
}

fn screen_index(screen: PresentScreen) -> usize {
    PresentScreen::ALL
        .iter()
        .position(|&s| s == screen)
        .unwrap_or(0)
}

/// The sample presentations made on `day` (days since 1970-01-01, UTC).
fn day_activity(day: i64, patients: &[PatientSummary]) -> Vec<Made> {
    let mut rng = Rng::new(day as u64 ^ 0x6463_5f73_616d_706c);
    let count = match weekday(day) {
        Weekday::Sunday => 0,
        Weekday::Saturday => rng.range(1, 3),
        _ => rng.range(3, 8),
    };
    // Appointments spread over the first seven and a half hours, so the
    // last showing still ends before DAY_END_S in most cases.
    let slot = (15 * 1800) / count.max(1) as i64;
    let mut previous = None;
    (0..count)
        .map(|i| {
            let patient = pick_patient(&mut rng, patients, previous);
            previous = Some(patient);
            let created_s = DAY_START_S + i as i64 * slot + rng.range(0, (slot / 2) as u64) as i64;
            presentation(&mut rng, &patients[patient], created_s)
        })
        .collect()
}

/// A patient other than the one before, with the Vietnamese-speaking
/// patient seen less often so English leads, then Spanish, then Vietnamese.
fn pick_patient(rng: &mut Rng, patients: &[PatientSummary], previous: Option<usize>) -> usize {
    let weight = |i: usize| -> u64 {
        if Some(i) == previous && patients.len() > 1 {
            0
        } else if patients[i].preferred_language.as_deref() == Some("vi") {
            1
        } else {
            3
        }
    };
    let total: u64 = (0..patients.len()).map(weight).sum();
    let mut roll = rng.range(0, total.max(1) - 1);
    for i in 0..patients.len() {
        if roll < weight(i) {
            return i;
        }
        roll -= weight(i);
    }
    0
}

fn presentation(rng: &mut Rng, patient: &PatientSummary, created_s: i64) -> Made {
    // Presentations are mostly in the patient's own language.
    let language = match patient.preferred_language.as_deref() {
        Some(tag) if tag != "en" && rng.chance(0.9) => tag.to_owned(),
        _ => "en".to_owned(),
    };
    let level = match rng.unit() {
        x if x < 0.16 => ReadingLevel::Simple,
        x if x < 0.92 => ReadingLevel::Standard,
        _ => ReadingLevel::Detailed,
    };
    let outcome = match rng.unit() {
        x if x < 0.88 => Outcome::Ready,
        x if x < 0.98 => Outcome::NeedsReview,
        _ => Outcome::Failed,
    };
    let sections = rng.range(5, 8) as u32;
    let held = match outcome {
        Outcome::Ready => 0,
        Outcome::NeedsReview => rng.range(1, 2) as u32,
        Outcome::Failed => sections,
    };
    // Matches the live benchmark: median about 22 s, 90th percentile about
    // 32 s, about $0.02 a presentation.
    let write_seconds = (22.0 * (0.28 * rng.normal()).exp()).clamp(12.0, 75.0);
    let cost_usd = match outcome {
        Outcome::Failed => 0.004 + 0.006 * rng.unit(),
        _ => 0.017 + 0.010 * rng.unit(),
    };
    let staff_edits = match outcome {
        Outcome::NeedsReview if rng.chance(0.7) => rng.range(1, 2) as u32,
        Outcome::Ready if rng.chance(0.15) => rng.range(1, 3) as u32,
        _ => 0,
    };
    let notes_confirmed = match rng.unit() {
        x if x < 0.05 => 2,
        x if x < 0.33 => 1,
        _ => 0,
    };
    let shown = match outcome {
        Outcome::Ready => rng.chance(0.88),
        Outcome::NeedsReview => rng.chance(0.75),
        Outcome::Failed => false,
    };
    let mut showings = Vec::new();
    if shown {
        let start_s = created_s + rng.range(120, 900) as i64;
        let first = showing(rng, start_s);
        // Some patients see it again later the same day, with a family
        // member or at checkout.
        let again = rng
            .chance(0.1)
            .then(|| first.end_s + rng.range(2700, 7200) as i64);
        showings.push(first);
        if let Some(start_s) = again {
            let second = showing(rng, start_s);
            if second.end_s <= DAY_END_S {
                showings.push(second);
            }
        }
        showings.retain(|s| s.end_s <= DAY_END_S);
    }
    Made {
        name: format!("{} {}", patient.first_name, patient.last_name),
        language,
        level,
        outcome,
        write_seconds,
        sections_passed: sections - held,
        sections_held: held,
        cost_usd,
        staff_edits,
        notes_confirmed,
        showings,
    }
}

/// One showing starting at `start_s`: a few minutes, spread unevenly over
/// the screens the patient opened.
fn showing(rng: &mut Rng, start_s: i64) -> Showing {
    let total = (330.0 * (0.45 * rng.normal()).exp()).clamp(75.0, 1500.0) as u64;
    let mut opened = [false; 5];
    let mut weights = [0.0; 5];
    for k in 0..5 {
        opened[k] = rng.chance(SCREEN_OPEN[k]);
        if opened[k] {
            weights[k] = SCREEN_WEIGHTS[k] * (0.6 + 0.8 * rng.unit());
        }
    }
    let sum: f64 = weights.iter().sum();
    let mut seconds = [0_u64; 5];
    for k in 0..5 {
        seconds[k] = (total as f64 * weights[k] / sum) as u64;
    }
    // Rounding leftovers go to the first screen, which is always open.
    seconds[0] += total - seconds.iter().sum::<u64>();

    let mut plays = [0_u32; 5];
    if rng.chance(0.22) {
        for _ in 0..if rng.chance(0.25) { 2 } else { 1 } {
            let k = pick_weighted(rng, &opened, [1, 1, 3, 2, 1]);
            plays[k] += 1;
        }
    }
    let questions = match rng.unit() {
        x if x < 0.015 => 2,
        x if x < 0.085 => 1,
        _ => 0,
    };
    Showing {
        end_s: start_s + total as i64,
        seconds,
        opened,
        plays,
        questions,
    }
}

fn pick_weighted(rng: &mut Rng, opened: &[bool; 5], weights: [u64; 5]) -> usize {
    let w = |k: usize| if opened[k] { weights[k] } else { 0 };
    let total: u64 = (0..5).map(w).sum();
    let mut roll = rng.range(0, total.max(1) - 1);
    for k in 0..5 {
        if roll < w(k) {
            return k;
        }
        roll -= w(k);
    }
    0
}

fn date(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn weekday(day: i64) -> Weekday {
    date(day * DAY_S).weekday()
}

/// `2026-11-29T16:05:00Z`, the format the database query produces.
fn rfc3339(seconds: i64) -> String {
    let t = date(seconds);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// SplitMix64: small, fast and good enough for made-up figures.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// Uniform in `lo..=hi`.
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }

    /// About standard normal: the sum of 12 uniforms, less 6.
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.unit()).sum::<f64>() - 6.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_core::analytics::{GenerationStats, PresentStats, ScreenStats};
    use dc_core::plan::PatientKey;

    fn patients() -> Vec<PatientSummary> {
        [
            ("Daniel", "Okafor", "en"),
            ("Maria Elena", "Ruiz", "es"),
            ("Leo", "Tran", "vi"),
            ("Priya", "Shah", "en"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (first, last, lang))| PatientSummary {
            key: PatientKey(i.to_string()),
            first_name: first.into(),
            last_name: last.into(),
            age_years: None,
            preferred_language: Some(lang.into()),
            appointment_time: None,
            is_guardian_presentation: false,
        })
        .collect()
    }

    fn empty() -> Activity {
        Activity {
            generation: GenerationStats::default(),
            write_seconds: Vec::new(),
            present: PresentStats::default(),
            showing_seconds: Vec::new(),
            screens: PresentScreen::ALL
                .into_iter()
                .map(|screen| ScreenStats {
                    screen,
                    seconds: 0,
                    sessions: 0,
                    narration_plays: 0,
                })
                .collect(),
            languages: Vec::new(),
            presented: Vec::new(),
        }
    }

    /// 2026-11-30 12:00 UTC, a Monday.
    const NOW_MS: i64 = 1_796_040_000_000;

    fn report(days: u32, now_ms: i64) -> dc_core::analytics::AnalyticsResponse {
        let mut a = empty();
        assert!(add(&mut a, &patients(), now_ms, days));
        a.finish(days, true)
    }

    #[test]
    fn no_patients_means_no_sample() {
        let mut a = empty();
        assert!(!add(&mut a, &[], NOW_MS, 90));
        assert_eq!(a.generation.presentations, 0);
    }

    #[test]
    fn same_day_gives_the_same_figures() {
        assert_eq!(report(30, NOW_MS), report(30, NOW_MS + 3 * 3600 * 1000));
    }

    #[test]
    fn shorter_periods_are_subsets() {
        let (week, month, quarter) = (report(7, NOW_MS), report(30, NOW_MS), report(90, NOW_MS));
        for (short, long) in [(&week, &month), (&month, &quarter)] {
            assert!(short.generation.presentations < long.generation.presentations);
            assert!(short.present.sessions < long.present.sessions);
            assert!(short.present.seconds < long.present.seconds);
            assert!(short.present.questions <= long.present.questions);
            for (s, l) in short.screens.iter().zip(&long.screens) {
                assert!(s.seconds <= l.seconds);
            }
        }
        // The week's rows are the newest rows of the month.
        let n = week.presented.len();
        assert_eq!(week.presented[..], month.presented[..n]);
    }

    #[test]
    fn a_small_practice_with_plausible_figures() {
        let r = report(90, NOW_MS);
        let g = &r.generation;
        // 3 to 8 a weekday and 1 to 3 on Saturdays over 89 days.
        assert!(
            (250..=520).contains(&g.presentations),
            "{}",
            g.presentations
        );
        assert_eq!(g.succeeded + g.needs_review + g.failed, g.presentations);
        assert!(g.succeeded * 100 / g.presentations >= 80);
        let p50 = g.p50_seconds.unwrap();
        let p90 = g.p90_seconds.unwrap();
        assert!((19.0..=25.0).contains(&p50), "{p50}");
        assert!((28.0..=37.0).contains(&p90), "{p90}");
        let per = g.cost_usd / f64::from(g.presentations);
        assert!((0.015..=0.025).contains(&per), "{per}");

        let p = &r.present;
        let median = p.median_seconds.unwrap();
        assert!((240..=420).contains(&median), "{median}");
        assert!(p.narration_plays < p.sessions / 2);
        assert!(p.questions > 0 && p.questions < p.sessions / 5);
        let by = |s: PresentScreen| r.screens[screen_index(s)].seconds;
        assert!(by(PresentScreen::Procedures) > by(PresentScreen::NextSteps));
        assert!(by(PresentScreen::Costs) > by(PresentScreen::AtAGlance));
        assert_eq!(r.screens.iter().map(|s| s.seconds).sum::<u64>(), p.seconds);

        assert_eq!(r.languages[0].language, "en");
        assert_eq!(r.languages[0].reading_level, ReadingLevel::Standard);
        assert!(r.languages.iter().any(|l| l.language == "es"));
        assert_eq!(r.presented.len(), 50);
        assert!(r.presented.iter().all(|row| row.sample
            && row.presentation_id.starts_with(ID_PREFIX)
            && row.last_presented_at.as_str() < "2026-11-30"));
    }

    #[test]
    fn nothing_on_sundays() {
        // 2026-11-29 was a Sunday.
        let sunday = NOW_MS / 1000 / DAY_S - 1;
        assert_eq!(weekday(sunday), Weekday::Sunday);
        assert!(day_activity(sunday, &patients()).is_empty());
        for day in sunday - 6..sunday {
            let n = day_activity(day, &patients()).len();
            match weekday(day) {
                Weekday::Saturday => assert!((1..=3).contains(&n)),
                _ => assert!((3..=8).contains(&n)),
            }
        }
    }

    #[test]
    fn times_are_utc_rfc3339() {
        assert_eq!(rfc3339(1_796_040_000), "2026-11-30T12:00:00Z");
    }
}
