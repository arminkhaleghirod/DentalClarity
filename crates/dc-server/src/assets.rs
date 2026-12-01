//! Serves the compiled web app, embedded at build time.
//!
//! Run `trunk build` in `crates/dc-web` before building the server for release.
//! Without a build the server still runs and answers API requests, and page
//! requests return a short notice.
//!
//! Bundle files go out compressed. [`precompress`] makes Brotli and gzip
//! copies of each one at the strongest settings, once, at startup. Until a
//! file's copies are ready, the compression layer in [`crate::router`]
//! compresses it on the fly at a faster setting.

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rust_embed::RustEmbed;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Write;
use std::sync::{LazyLock, Mutex, PoisonError};

#[derive(RustEmbed)]
#[folder = "../dc-web/dist"]
#[allow_missing = true]
struct WebApp;

pub async fn serve(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(response) = file(path, &headers) {
        return response;
    }
    // Client-side routes fall back to the app shell. Missing asset files do not.
    if path.contains('.') {
        return StatusCode::NOT_FOUND.into_response();
    }
    file("index.html", &headers).unwrap_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "The web app has not been built. Run `trunk build` in crates/dc-web.",
        )
            .into_response()
    })
}

fn file(path: &str, request: &HeaderMap) -> Option<Response> {
    let asset = WebApp::get(path)?;
    let mime = asset.metadata.mimetype().to_owned();
    let hash = asset.metadata.sha256_hash();
    Some(respond(path, asset.data, mime, hash, request))
}

/// The response for one bundle file: a precompressed copy when the client
/// takes one and it is ready, otherwise the file as it is.
fn respond(
    path: &str,
    data: Cow<'static, [u8]>,
    mime: String,
    hash: [u8; 32],
    request: &HeaderMap,
) -> Response {
    let cache = if path == "index.html" {
        "no-cache"
    } else if is_fingerprinted(path) {
        // Trunk names bundle files after their content hash, so a changed
        // file always gets a new name and the old one can be cached forever.
        "public, max-age=31536000, immutable"
    } else {
        // Files that keep their name when edited, such as illustrations.
        "public, max-age=3600"
    };
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, cache.to_owned()),
    ];
    match precompressed(path, &hash, request) {
        Some((coding, body)) => (
            headers,
            [
                (header::CONTENT_ENCODING, HeaderValue::from_static(coding)),
                (header::VARY, HeaderValue::from_static("accept-encoding")),
            ],
            body,
        )
            .into_response(),
        // A borrowed body (a release build) goes out without a copy.
        None => (headers, data).into_response(),
    }
}

// Precompression --------------------------------------------------------------

/// Files smaller than this are left to the compression layer.
const PRECOMPRESS_MIN_BYTES: usize = 1024;

/// Brotli and gzip copies of one bundle file. `hash` is the SHA-256 of the
/// file they were made from, so a debug build, which reads files from disk
/// and sees them change, never serves a copy of an older file.
struct Encoded {
    hash: [u8; 32],
    br: Option<Bytes>,
    gzip: Option<Bytes>,
}

static ENCODED: LazyLock<Mutex<HashMap<String, Encoded>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Makes compressed copies of every compressible bundle file and returns
/// how many it made. Brotli at its strongest setting takes a few seconds of
/// CPU for the WebAssembly module, so run this on a blocking thread. The
/// copies are made once, and the module comes out about a fifth smaller
/// than at the compression layer's on-the-fly setting.
pub fn precompress() -> usize {
    let mut count = 0;
    for path in WebApp::iter() {
        let Some(asset) = WebApp::get(&path) else {
            continue;
        };
        let (mime, hash) = (asset.metadata.mimetype(), asset.metadata.sha256_hash());
        if store(&path, &asset.data, mime, hash) {
            count += 1;
        }
    }
    count
}

/// Compresses one file into the cache, if it is worth compressing.
fn store(path: &str, data: &[u8], mime: &str, hash: [u8; 32]) -> bool {
    if data.len() < PRECOMPRESS_MIN_BYTES || !compressible(mime) {
        return false;
    }
    let encoded = Encoded {
        hash,
        br: brotli(data).map(Bytes::from),
        gzip: gzip(data).map(Bytes::from),
    };
    ENCODED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_owned(), encoded);
    true
}

/// Text formats and WebAssembly. Images other than SVG come compressed.
fn compressible(mime: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/javascript" | "application/json" | "application/wasm" | "image/svg+xml"
        )
}

fn brotli(data: &[u8]) -> Option<Vec<u8>> {
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        lgwin: 22,
        ..Default::default()
    };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut &data[..], &mut out, &params).ok()?;
    (out.len() < data.len()).then_some(out)
}

fn gzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(data).ok()?;
    let out = encoder.finish().ok()?;
    (out.len() < data.len()).then_some(out)
}

/// The best stored copy of `path` that the request accepts: Brotli, then
/// gzip.
fn precompressed(
    path: &str,
    hash: &[u8; 32],
    request: &HeaderMap,
) -> Option<(&'static str, Bytes)> {
    let cache = ENCODED.lock().unwrap_or_else(PoisonError::into_inner);
    let encoded = cache.get(path).filter(|e| &e.hash == hash)?;
    if let Some(br) = encoded.br.as_ref().filter(|_| accepts(request, "br")) {
        return Some(("br", br.clone()));
    }
    let gzip = encoded.gzip.as_ref().filter(|_| accepts(request, "gzip"))?;
    Some(("gzip", gzip.clone()))
}

/// Whether `Accept-Encoding` lists `coding` with a weight above zero.
fn accepts(request: &HeaderMap, coding: &str) -> bool {
    request
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|item| {
            let mut parts = item.split(';');
            let name = parts.next().unwrap_or_default().trim();
            name.eq_ignore_ascii_case(coding)
                && parts.all(|p| {
                    let weight = p.trim().strip_prefix("q=").map(|q| q.trim().parse::<f32>());
                    !matches!(weight, Some(Ok(q)) if q <= 0.0)
                })
        })
}

/// Whether a file name carries a content hash, like `dc-web-821f1201088705e_bg.wasm`
/// or `staff-419279d036edb34c.css`: a run of at least 12 hex digits after a dash.
fn is_fingerprinted(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    stem.split('-').skip(1).any(|part| {
        let hex = part.trim_end_matches("_bg");
        hex.len() >= 12 && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// The Content Security Policy for every response.
///
/// Trunk loads the WebAssembly module from a small inline script. Instead of
/// allowing inline scripts in general, the policy allows exactly the inline
/// scripts in the served `index.html`, by hash.
///
/// A release build embeds `index.html`, so it never changes. A debug build
/// reads it from `crates/dc-web/dist` on each request, and `trunk build`
/// rewrites it whenever the bundle changes. So the policy is kept against
/// the file's own SHA-256 and rebuilt when that changes; one computed at
/// first use would block the loader script of every later build. Each
/// rebuilt policy is leaked to stay `'static`, which costs a few hundred
/// bytes per rebuild in development and nothing in a release build.
pub fn content_security_policy() -> &'static str {
    static POLICY: Mutex<Option<([u8; 32], &'static str)>> = Mutex::new(None);
    let index = WebApp::get("index.html");
    let key = index
        .as_ref()
        .map(|f| f.metadata.sha256_hash())
        .unwrap_or_default();
    let mut cached = POLICY.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((cached_key, policy)) = *cached
        && cached_key == key
    {
        return policy;
    }
    let hashes: String = index
        .map(|f| inline_script_hashes(&String::from_utf8_lossy(&f.data)))
        .unwrap_or_default()
        .iter()
        .map(|h| format!(" '{h}'"))
        .collect();
    let policy: &'static str = format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{hashes}; \
         style-src 'self'; img-src 'self' data:; media-src 'self' blob:; connect-src 'self'; \
         font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; \
         form-action 'self'"
    )
    .leak();
    *cached = Some((key, policy));
    policy
}

/// `sha256-…` sources for every inline `<script>` element in `html`.
fn inline_script_hashes(html: &str) -> Vec<String> {
    let mut hashes = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        rest = &rest[start..];
        let Some(tag_end) = rest.find('>') else { break };
        let tag = &rest[..tag_end];
        let body_start = tag_end + 1;
        let Some(close) = rest[body_start..].find("</script>") else {
            break;
        };
        if !tag.contains("src=") {
            let body = &rest[body_start..body_start + close];
            hashes.push(format!(
                "sha256-{}",
                STANDARD.encode(Sha256::digest(body.as_bytes()))
            ));
        }
        rest = &rest[body_start + close..];
    }
    hashes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_only_inline_scripts() {
        let html = r#"<script src="/a.js"></script><script type="module">init()</script>"#;
        let hashes = inline_script_hashes(html);
        assert_eq!(hashes.len(), 1);
        let expected = STANDARD.encode(Sha256::digest(b"init()"));
        assert_eq!(hashes[0], format!("sha256-{expected}"));
    }

    #[test]
    fn only_fingerprinted_files_are_immutable() {
        assert!(is_fingerprinted("dc-web-821f1201088705e_bg.wasm"));
        assert!(is_fingerprinted("staff-419279d036edb34c.css"));
        assert!(is_fingerprinted("dc-web-c1a64fa8a15941e3.js"));
        assert!(!is_fingerprinted("illustrations/root_canal.svg"));
        assert!(!is_fingerprinted("illustrations/filling_composite.svg"));
        assert!(!is_fingerprinted("index.html"));
    }

    fn accepting(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_str(value).unwrap(),
        );
        headers
    }

    fn header(response: &Response, name: header::HeaderName) -> Option<&str> {
        response.headers().get(name).map(|v| v.to_str().unwrap())
    }

    async fn body(response: Response) -> Vec<u8> {
        axum::body::to_bytes(response.into_body(), 1 << 24)
            .await
            .unwrap()
            .to_vec()
    }

    /// A made-up bundle file, compressible and over the size floor.
    fn bundle(seed: &str) -> Vec<u8> {
        (0..400)
            .map(|i| format!("export function {seed}_{i}() {{ return {i}; }}\n"))
            .collect::<String>()
            .into_bytes()
    }

    #[test]
    fn reads_accept_encoding_weights() {
        assert!(accepts(&accepting("gzip, deflate, br, zstd"), "br"));
        assert!(accepts(&accepting("gzip;q=1.0, BR;q=0.5"), "br"));
        assert!(!accepts(&accepting("gzip, br;q=0"), "br"));
        assert!(!accepts(&accepting("gzip"), "br"));
        assert!(!accepts(&HeaderMap::new(), "gzip"));
    }

    #[tokio::test]
    async fn serves_the_best_precompressed_copy_the_client_takes() {
        let path = "dc-web-0123456789abcdef.js";
        let data = bundle("serve");
        let hash: [u8; 32] = Sha256::digest(&data).into();
        assert!(store(path, &data, "text/javascript", hash));
        let send = |accept: Option<&str>| {
            let request = accept.map(accepting).unwrap_or_default();
            respond(
                path,
                Cow::Owned(data.clone()),
                "text/javascript".into(),
                hash,
                &request,
            )
        };

        let br = send(Some("gzip, deflate, br"));
        assert_eq!(header(&br, header::CONTENT_ENCODING), Some("br"));
        assert_eq!(header(&br, header::VARY), Some("accept-encoding"));
        assert_eq!(
            header(&br, header::CACHE_CONTROL),
            Some("public, max-age=31536000, immutable")
        );
        let mut decoded = Vec::new();
        brotli::BrotliDecompress(&mut &body(br).await[..], &mut decoded).unwrap();
        assert_eq!(decoded, data);

        let gz = send(Some("gzip"));
        assert_eq!(header(&gz, header::CONTENT_ENCODING), Some("gzip"));
        let mut decoded = Vec::new();
        std::io::Read::read_to_end(
            &mut flate2::read::GzDecoder::new(&body(gz).await[..]),
            &mut decoded,
        )
        .unwrap();
        assert_eq!(decoded, data);

        let plain = send(None);
        assert_eq!(header(&plain, header::CONTENT_ENCODING), None);
        assert_eq!(body(plain).await, data);
    }

    #[tokio::test]
    async fn never_serves_a_copy_of_an_older_file() {
        let path = "illustrations/stale_test.svg";
        let old = bundle("old");
        let old_hash: [u8; 32] = Sha256::digest(&old).into();
        assert!(store(path, &old, "image/svg+xml", old_hash));
        let new = bundle("new");
        let new_hash: [u8; 32] = Sha256::digest(&new).into();
        let response = respond(
            path,
            Cow::Owned(new.clone()),
            "image/svg+xml".into(),
            new_hash,
            &accepting("br, gzip"),
        );
        assert_eq!(header(&response, header::CONTENT_ENCODING), None);
        assert_eq!(
            header(&response, header::CACHE_CONTROL),
            Some("public, max-age=3600")
        );
        assert_eq!(body(response).await, new);
    }

    #[tokio::test]
    async fn index_is_revalidated_even_when_compressed() {
        let data = bundle("index");
        let hash: [u8; 32] = Sha256::digest(&data).into();
        assert!(store("index.html", &data, "text/html", hash));
        let response = respond(
            "index.html",
            Cow::Owned(data),
            "text/html".into(),
            hash,
            &accepting("br"),
        );
        assert_eq!(header(&response, header::CONTENT_ENCODING), Some("br"));
        assert_eq!(header(&response, header::CACHE_CONTROL), Some("no-cache"));
    }

    #[test]
    fn skips_small_and_already_compressed_files() {
        let hash = [0; 32];
        assert!(!store("tiny.css", b"a{}", "text/css", hash));
        assert!(!store("logo.png", &bundle("png"), "image/png", hash));
        assert!(compressible("application/wasm"));
        assert!(!compressible("audio/mpeg"));
    }

    #[test]
    fn policy_blocks_framing_and_plugins() {
        let policy = content_security_policy();
        assert!(policy.contains("frame-ancestors 'none'"));
        assert!(policy.contains("object-src 'none'"));
        assert!(!policy.contains("unsafe-inline"));
    }
}
