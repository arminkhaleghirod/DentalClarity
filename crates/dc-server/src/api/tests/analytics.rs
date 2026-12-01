//! Engagement reports from the patient screens and the staff analytics
//! summary (milestone M8).

use super::present::{demo_presentation, exit, start_present};
use super::*;
use dc_core::analytics::{AnalyticsResponse, PresentScreen};
use dc_core::content::ReadingLevel;
use dc_core::present::ExitPresentResponse;

async fn report(client: &mut Client, body: serde_json::Value) -> Response {
    client
        .send(Method::POST, "/api/present/analytics", Some(body))
        .await
}

async fn analytics(client: &mut Client, query: &str) -> Response {
    client
        .send(Method::GET, &format!("/api/staff/analytics{query}"), None)
        .await
}

#[tokio::test]
async fn present_reports_add_up_on_the_analytics_screen() {
    let (app, db, _state, mut client, id) = demo_presentation().await;
    assert_eq!(
        start_present(&mut client, &id).await.status(),
        StatusCode::OK
    );
    // The showing started a minute ago.
    sqlx::query("UPDATE present_events SET at = at - 60000 WHERE kind = 'open'")
        .execute(&db)
        .await
        .unwrap();

    let view =
        |screen: &str, seconds: u32| json!({"kind": "view", "screen": screen, "seconds": seconds});
    for body in [
        view("at_a_glance", 15),
        view("costs", 10),
        json!({"kind": "narration", "screen": "costs"}),
        // More than has passed since the showing started: capped.
        view("costs", 100),
    ] {
        assert_eq!(
            report(&mut client, body).await.status(),
            StatusCode::NO_CONTENT
        );
    }
    // Unknown screens and kinds are rejected.
    for body in [
        view("settings", 5),
        json!({"kind": "click", "screen": "costs"}),
    ] {
        assert!(report(&mut client, body).await.status().is_client_error());
    }
    // While Present mode runs, the locked staff session cannot read it.
    assert_eq!(
        analytics(&mut client, "").await.status(),
        StatusCode::LOCKED
    );

    let exited: ExitPresentResponse = json_body(exit(&mut client, json!({})).await).await;
    client.csrf = Some(exited.csrf_token);
    let summary: AnalyticsResponse = json_body(analytics(&mut client, "?days=7").await).await;
    // Demo mode adds the same sample activity for every visitor; a visitor
    // with no activity of their own sees only that.
    let base: AnalyticsResponse =
        json_body(analytics(&mut demo_visitor_of(&app).await, "?days=7").await).await;
    assert!(summary.sample && base.sample);
    assert_eq!(summary.days, 7);
    assert_eq!(
        summary.generation.presentations,
        base.generation.presentations + 1
    );
    assert_eq!(summary.present.sessions, base.present.sessions + 1);
    assert_eq!(
        summary.present.presentations,
        base.present.presentations + 1
    );
    // 15 + 10 + the 40 seconds left of the minute (60 + 5 slack - 25), or
    // one more if the test crossed a second boundary.
    let seconds = summary.present.seconds - base.present.seconds;
    assert!((65..=66).contains(&seconds));
    assert_eq!(
        summary.present.narration_plays,
        base.present.narration_plays + 1
    );
    let english = |r: &AnalyticsResponse| {
        r.languages
            .iter()
            .find(|l| l.language == "en" && l.reading_level == ReadingLevel::Standard)
            .map_or((0, 0), |l| (l.presentations, l.showings))
    };
    let (mine, theirs) = (english(&summary), english(&base));
    assert_eq!((mine.0 - theirs.0, mine.1 - theirs.1), (1, 1));
    let costs = |r: &AnalyticsResponse| {
        r.screens
            .iter()
            .find(|s| s.screen == PresentScreen::Costs)
            .cloned()
            .unwrap()
    };
    let (mine, theirs) = (costs(&summary), costs(&base));
    assert_eq!(mine.seconds - theirs.seconds, seconds - 15);
    assert_eq!(
        (
            mine.sessions - theirs.sessions,
            mine.narration_plays - theirs.narration_plays
        ),
        (1, 1)
    );
    assert_eq!(summary.screens.len(), PresentScreen::ALL.len());
    // The real showing is the most recent; sample rows end yesterday.
    let row = &summary.presented[0];
    assert_eq!(row.presentation_id, id);
    assert!(!row.sample);
    assert_eq!((row.sessions, row.screens_viewed), (1, 2));
    assert!(summary.presented[1..].iter().all(|r| r.sample));

    assert_eq!(
        analytics(&mut client, "?days=3").await.status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn analytics_are_scoped_to_the_visitor() {
    let (app, _db, _state, mut client, id) = demo_presentation().await;
    assert_eq!(
        start_present(&mut client, &id).await.status(),
        StatusCode::OK
    );
    let mut other = demo_visitor_of(&app).await;
    let summary: AnalyticsResponse = json_body(analytics(&mut other, "").await).await;
    assert_eq!(summary.days, 30);
    // Only the shared sample activity, none of the first visitor's.
    assert!(summary.sample);
    assert!(
        summary
            .presented
            .iter()
            .all(|r| r.sample && r.presentation_id != id)
    );
}

/// DECISIONS E39: demo mode shows a made-up practice's activity, the same on
/// every load, with each shorter period inside the longer ones.
#[tokio::test]
async fn demo_analytics_include_stable_sample_activity() {
    let mut client = demo_visitor().await;
    let week: AnalyticsResponse = json_body(analytics(&mut client, "?days=7").await).await;
    let month: AnalyticsResponse = json_body(analytics(&mut client, "?days=30").await).await;
    let quarter: AnalyticsResponse = json_body(analytics(&mut client, "?days=90").await).await;
    let again: AnalyticsResponse = json_body(analytics(&mut client, "?days=30").await).await;
    assert_eq!(again, month);
    for r in [&week, &month, &quarter] {
        assert!(r.sample);
        assert!(r.generation.presentations > 0);
        assert!(r.present.sessions > 0);
        assert!(!r.presented.is_empty());
        assert!(r.presented.iter().all(|row| row.sample));
    }
    assert!(week.present.sessions < month.present.sessions);
    assert!(month.present.sessions < quarter.present.sessions);
    // Sample rows are named after patients in the synthetic practice.
    let names = [
        "Daniel Okafor",
        "Maria Elena Ruiz",
        "Leo Tran",
        "Priya Shah",
        "Walter Brooks",
        "Samuel Ortiz",
        "Ruth Abernathy",
        "Grace Holloway",
    ];
    assert!(
        quarter
            .presented
            .iter()
            .all(|row| names.contains(&row.patient_display_name.as_str()))
    );
}

/// DECISIONS E39: clinical mode never adds sample activity.
#[tokio::test]
async fn clinical_analytics_have_no_sample_activity() {
    let mut client = Client::new(app(Mode::Clinical).await);
    set_up(&mut client).await;
    for days in ["7", "30", "90"] {
        let r: AnalyticsResponse =
            json_body(analytics(&mut client, &format!("?days={days}")).await).await;
        assert!(!r.sample);
        assert_eq!(r.generation.presentations, 0);
        assert_eq!(r.present.sessions, 0);
        assert_eq!(r.present.seconds, 0);
        assert!(r.screens.iter().all(|s| s.seconds == 0));
        assert!(r.languages.is_empty());
        assert!(r.presented.is_empty());
    }
}

async fn demo_visitor_of(app: &Router) -> Client {
    visitor_of(app).await
}

/// FR-ANLY-04: engagement rows hold ids, enums and numbers, never names or
/// free text.
#[tokio::test]
async fn engagement_rows_have_no_free_text_columns() {
    let (_app, db, _state, _client, _id) = demo_presentation().await;
    let columns: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM pragma_table_info('present_events')")
            .fetch_all(&db)
            .await
            .unwrap();
    let names: Vec<&str> = columns.iter().map(|(n,)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "presentation_id",
            "version",
            "session",
            "kind",
            "screen",
            "seconds",
            "at"
        ]
    );
}
