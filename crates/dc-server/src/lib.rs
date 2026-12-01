//! HTTP server: JSON API under `/api`, and the embedded web app for every other path.

pub mod ai_calls;
pub mod api;
pub mod assets;
pub mod audit;
pub mod bench;
pub mod clinical;
pub mod config;
pub mod credentials;
pub mod generation;
pub mod http;
pub mod jobs;
pub mod limits;
pub mod logo;
pub mod narration;
pub mod pricing;
pub mod qa;
pub mod secrets;
pub mod security;
pub mod server;
pub mod service;
pub mod sessions;
pub mod settings;
pub mod storage;
pub mod sync;
pub mod tls;
pub mod versions;

use axum::Router;
use axum::middleware::from_fn_with_state;
use config::HttpConfig;
use dc_core::Mode;
use dc_knowledge::{CodeMap, KnowledgeBase};
use dc_pms::PmsConnector;
use generation::Generation;
use jobs::Jobs;
use limits::Limits;
use sqlx::SqlitePool;
use std::sync::Arc;
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{NotForContentType, Predicate, SizeAbove};
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub mode: Mode,
    pub http: Arc<HttpConfig>,
    pub db: SqlitePool,
    pub pms: Arc<dyn PmsConnector>,
    /// Code map for names and categories. The same map as `kb.codes`.
    pub codes: Arc<CodeMap>,
    /// Code map plus the educational entries used by the generation pipeline.
    pub kb: Arc<KnowledgeBase>,
    /// Models for the generation pipeline. `None` when no provider is
    /// configured: clinical mode without `DC_AI_PROVIDER=aws` (or a build
    /// without the `aws` feature), or demo mode without an API key.
    pub generation: Option<Arc<Generation>>,
    /// Generation job slots and the create lock.
    pub jobs: Arc<Jobs>,
    pub limits: Arc<Limits>,
    /// Shown before a practice name is configured in settings.
    pub default_practice_name: String,
    /// One-time code required to create the staff account on a fresh
    /// clinical install. Printed to the server console at startup.
    pub setup_code: Arc<std::sync::Mutex<Option<String>>>,
    /// Sentence narration and its audio cache (`narration::clip`).
    pub narration: Arc<narration::Narration>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api", api::routes(&state))
        .fallback(assets::serve)
        .layer(from_fn_with_state(state.clone(), security::headers))
        .layer(compression())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Brotli or gzip, as the client prefers, for JSON and for bundle files whose
/// precompressed copies are not ready yet (see [`assets::precompress`]).
/// Level 4 keeps it to milliseconds per response. Audio, raster images and
/// PDFs are compressed already, and responses under 1 KiB gain too little.
fn compression() -> CompressionLayer<impl Predicate> {
    let predicate = SizeAbove::new(1024)
        .and(NotForContentType::GRPC)
        .and(NotForContentType::IMAGES)
        .and(NotForContentType::SSE)
        .and(NotForContentType::const_new("audio/"))
        .and(NotForContentType::const_new("application/pdf"));
    CompressionLayer::new()
        .quality(CompressionLevel::Precise(4))
        .compress_when(predicate)
}
