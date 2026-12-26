use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tower_http::services::{ServeDir, ServeFile};

const COOKIE_NAME: &str = "asala_progress";
const COOKIE_MAX_AGE: u64 = 60 * 60 * 24 * 365; // 1 year
const CATALOG_JSON: &str = include_str!("../data/cards.json");

#[derive(Clone)]
struct AppState {
    catalog: &'static Value,
    /// Where the built frontend lives (frontend/dist).
    static_dir: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateResponse {
    collected: Vec<String>,
    /// Number of collected cards. The card box (牌盒) is NOT counted here.
    count: usize,
    /// Total playable cards (54). The box is tracked separately via `box`.
    total: usize,
    /// Whether all 54 cards are collected.
    complete: bool,
    /// Whether the card box itself has been obtained.
    box_owned: bool,
    /// Unix seconds of the last change, carried inside the cookie.
    updated_at: Option<u64>,
}

#[derive(Deserialize)]
struct ToggleRequest {
    id: String,
}

#[derive(Deserialize)]
struct SetRequest {
    ids: Vec<String>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn catalog_snapshot() -> &'static Value {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(CATALOG_JSON).expect("invalid cards.json"))
}

fn card_ids() -> &'static Vec<String> {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        catalog_snapshot()["cards"]
            .as_array()
            .expect("cards array")
            .iter()
            .map(|c| c["id"].as_str().expect("card id").to_string())
            .collect()
    })
}

fn decode_cookie(raw: &str) -> ([bool; 64], Option<u64>) {
    let mut bits = [false; 64];
    // Format: v1.<base64url bitset>.<unix ts>
    let mut parts = raw.split('.');
    if parts.next() != Some("v1") {
        return (bits, None);
    }
    let Some(payload) = parts.next() else {
        return (bits, None);
    };
    let ts = parts.next().and_then(|s| s.parse::<u64>().ok());
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload) else {
        return (bits, None);
    };
    let total = card_ids().len().min(64);
    for i in 0..total {
        if let Some(byte) = bytes.get(i / 8) {
            bits[i] = (byte >> (i % 8)) & 1 == 1;
        }
    }
    (bits, ts)
}

fn read_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE_NAME).then(|| value.to_string())
    })
}

fn set_cookie_header(bits: &[bool; 64], ts: u64) -> String {
    let mut bytes = [0u8; 8];
    for (i, on) in bits.iter().enumerate() {
        if *on {
            bytes[i / 8] |= 1 << (i % 8);
        }
    }
    let payload = URL_SAFE_NO_PAD.encode(bytes);
    format!(
        "{COOKIE_NAME}=v1.{payload}.{ts}; Path=/; Max-Age={COOKIE_MAX_AGE}; SameSite=Lax"
    )
}

fn clear_cookie_header() -> String {
    format!("{COOKIE_NAME}=; Path=/; Max-Age=0; SameSite=Lax")
}

fn bits_to_ids(bits: &[bool; 64]) -> Vec<String> {
    card_ids()
        .iter()
        .enumerate()
        .filter(|(i, _)| bits.get(*i).copied().unwrap_or(false))
        .map(|(_, id)| id.clone())
        .collect()
}

/// A card id that is the box rather than a playable card.
fn is_box(id: &str) -> bool {
    id == "box"
}

fn build_response(bits: &[bool; 64], updated_at: Option<u64>) -> StateResponse {
    let collected = bits_to_ids(bits);
    let total = card_ids().iter().filter(|id| !is_box(id)).count();
    let count = collected.iter().filter(|id| !is_box(id)).count();
    let box_owned = collected.iter().any(|id| is_box(id));
    StateResponse {
        count,
        complete: total > 0 && count == total,
        box_owned,
        collected,
        total,
        updated_at,
    }
}

async fn get_cards(State(state): State<AppState>) -> Json<Value> {
    Json(state.catalog.clone())
}

async fn get_state(State(_state): State<AppState>, headers: HeaderMap) -> Json<StateResponse> {
    let (bits, ts) = match read_cookie(&headers) {
        Some(raw) => decode_cookie(&raw),
        None => ([false; 64], None),
    };
    Json(build_response(&bits, ts))
}

async fn toggle_card(
    State(_state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ToggleRequest>,
) -> impl IntoResponse {
    let Some(idx) = card_ids().iter().position(|id| *id == body.id) else {
        return (
            StatusCode::BAD_REQUEST,
            HeaderMap::new(),
            Json(serde_json::json!({ "error": "unknown card id" })),
        );
    };
    let (mut bits, _) = match read_cookie(&headers) {
        Some(raw) => decode_cookie(&raw),
        None => ([false; 64], None),
    };
    bits[idx] = !bits[idx];
    let ts = now_unix();
    let cookie = set_cookie_header(&bits, ts);
    let mut out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&cookie) {
        out.insert(header::SET_COOKIE, v);
    }
    (
        StatusCode::OK,
        out,
        Json(serde_json::to_value(build_response(&bits, Some(ts))).unwrap()),
    )
}

async fn set_state(
    State(_state): State<AppState>,
    Json(body): Json<SetRequest>,
) -> impl IntoResponse {
    let mut bits = [false; 64];
    for id in &body.ids {
        if let Some(idx) = card_ids().iter().position(|c| c == id) {
            bits[idx] = true;
        }
    }
    let ts = now_unix();
    let cookie = set_cookie_header(&bits, ts);
    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Json(serde_json::to_value(build_response(&bits, Some(ts))).unwrap()),
    )
}

async fn reset_state() -> impl IntoResponse {
    let bits = [false; 64];
    (
        StatusCode::OK,
        [(header::SET_COOKIE, clear_cookie_header())],
        Json(serde_json::to_value(build_response(&bits, None)).unwrap()),
    )
}

fn find_static_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("STATIC_DIR") {
        return PathBuf::from(dir);
    }
    let candidates = [
        PathBuf::from("frontend/dist"),
        PathBuf::from("../frontend/dist"),
        PathBuf::from("dist"),
    ];
    for c in &candidates {
        if c.join("index.html").exists() {
            return c.clone();
        }
    }
    candidates[0].clone()
}

#[tokio::main]
async fn main() {
    let state = AppState {
        catalog: catalog_snapshot(),
        static_dir: find_static_dir(),
    };
    let index = state.static_dir.join("index.html");
    println!(
        "[asala-cardbox] serving static from {} (index exists: {})",
        state.static_dir.display(),
        index.exists()
    );

    let api = Router::new()
        .route("/cards", get(get_cards))
        .route("/state", get(get_state))
        .route("/toggle", post(toggle_card))
        .route("/set", post(set_state))
        .route("/reset", post(reset_state));

    let static_service = ServeDir::new(&state.static_dir).fallback(ServeFile::new(&index));

    let app = Router::new()
        .nest("/api", api)
        .fallback_service(static_service)
        .with_state(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");
    println!("[asala-cardbox] listening on http://localhost:{port}");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("server error");
}
