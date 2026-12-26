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
use deadpool_postgres::Pool;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower_http::services::{ServeDir, ServeFile};

mod auth;
mod db;

use auth::{SESSION_COOKIE, SESSION_MAX_AGE};

const COOKIE_NAME: &str = "asala_progress";
const COOKIE_MAX_AGE: u64 = 60 * 60 * 24 * 365; // 1 year
/// Cookie v1 的位图顺序（黑桃开始的老顺序），用于把旧 Cookie 迁移到新顺序。
const LEGACY_V1_ORDER: [&str; 55] = [
    "spade-A", "spade-2", "spade-3", "spade-4",
    "spade-5", "spade-6", "spade-7", "spade-8",
    "spade-9", "spade-10", "spade-J", "spade-Q",
    "spade-K", "heart-A", "heart-2", "heart-3",
    "heart-4", "heart-5", "heart-6", "heart-7",
    "heart-8", "heart-9", "heart-10", "heart-J",
    "heart-Q", "heart-K", "club-A", "club-2",
    "club-3", "club-4", "club-5", "club-6",
    "club-7", "club-8", "club-9", "club-10",
    "club-J", "club-Q", "club-K", "diamond-A",
    "diamond-2", "diamond-3", "diamond-4", "diamond-5",
    "diamond-6", "diamond-7", "diamond-8", "diamond-9",
    "diamond-10", "diamond-J", "diamond-Q", "diamond-K",
    "joker-big", "joker-small", "box",
];


const CATALOG_JSON: &str = include_str!("../data/cards.json");

#[derive(Clone)]
struct AppState {
    catalog: &'static Value,
    static_dir: PathBuf,
    db: Option<Pool>,
    /// 由环境变量 ADMIN_USERNAME 指定的管理员：始终是管理员，不可取消权限、不可删除。
    protected_admin: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateResponse {
    /// 已收集的牌 id（来自 cookie 或云端，取决于来源）
    collected: Vec<String>,
    count: usize,
    total: usize,
    complete: bool,
    box_owned: bool,
    updated_at: Option<u64>,
    /// 数据来源：local（Cookie）或 cloud（PostgreSQL）
    source: &'static str,
    /// 登录用户（未登录为 null）
    user: Option<String>,
    /// 当前用户是否为管理员
    is_admin: bool,
    /// 云端数据是否与本地不同（有差异时前端提示）
    cloud_differs: bool,
    cloud_collected: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ToggleRequest {
    id: String,
}

#[derive(Deserialize)]
struct SetRequest {
    ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credentials {
    username: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordRequest {
    old_password: String,
    new_password: String,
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

/// The card box is tracked separately and never counted in progress.
fn is_box(id: &str) -> bool {
    id == "box"
}

fn bits_to_ids(bits: &[bool; 64]) -> Vec<String> {
    card_ids()
        .iter()
        .enumerate()
        .filter(|(i, _)| bits.get(*i).copied().unwrap_or(false))
        .map(|(_, id)| id.clone())
        .collect()
}

/// 只保留合法的牌 id 并去重，保持顺序。
fn normalize_ids<I: IntoIterator<Item = String>>(ids: I) -> Vec<String> {
    let all = card_ids();
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if all.iter().any(|c| *c == id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// 生成进度 Cookie。
///
/// 现在的格式是「按 id 存」（key 方式），和卡牌顺序无关：
///   `asala_progress=v3.<牌id用点号连接>.<时间戳>`
/// 例如 `asala_progress=v3.heart-A.spade-K.box.1798300000`
///
/// 以前用位图（v1/v2）时，位序绑定了 cards.json 的顺序，一重排就错位，
/// 所以这里仍保留 v1/v2 位图的只读兼容解码，写入统一走 v3。
fn ids_to_cookie(ids: &[String], ts: u64) -> String {
    let joined = ids.join(".");
    format!(
        "{COOKIE_NAME}=v3.{joined}.{ts}; Path=/; Max-Age={COOKIE_MAX_AGE}; SameSite=Lax"
    )
}

/// 解析进度 Cookie，返回 (牌 id 列表, 时间戳)。
/// 兼容旧版位图（v1/v2），新写入一律是 v3 的 id 列表。
fn decode_cookie(raw: &str) -> (Vec<String>, Option<u64>) {
    let mut parts = raw.split('.').collect::<Vec<_>>();
    let Some(version) = parts.first().copied() else {
        return (Vec::new(), None);
    };

    match version {
        // v3: key 方式，点号分隔的牌 id
        "v3" => {
            // 末尾是时间戳；中间都可能为空（没有收集任何牌时是 `v3..<ts>`）
            let ts = parts
                .last()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let ids = if parts.len() > 2 {
                parts[1..parts.len() - 1].iter().map(|s| s.to_string()).collect()
            } else {
                Vec::new()
            };
            (normalize_ids(ids), Some(ts))
        }
        // v1: 老位图（黑桃→红桃→梅花→方片→大王→小王→牌盒），按 id 映射到当前顺序
        "v1" => {
            let payload = parts.get(1).copied().unwrap_or("");
            let ts = parts.get(2).and_then(|s| s.parse::<u64>().ok());
            let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload) else {
                return (Vec::new(), ts);
            };
            let mut ids = Vec::new();
            for i in 0..LEGACY_V1_ORDER.len().min(64) {
                let Some(byte) = bytes.get(i / 8) else { continue };
                if (byte >> (i % 8)) & 1 == 1 {
                    ids.push(LEGACY_V1_ORDER[i].to_string());
                }
            }
            (normalize_ids(ids), ts)
        }
        // v2: 位图，位序与 cards.json 顺序一致
        "v2" => {
            let payload = parts.get(1).copied().unwrap_or("");
            let ts = parts.get(2).and_then(|s| s.parse::<u64>().ok());
            let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload) else {
                return (Vec::new(), ts);
            };
            let mut bits = [false; 64];
            for i in 0..card_ids().len().min(64) {
                if let Some(byte) = bytes.get(i / 8) {
                    bits[i] = (byte >> (i % 8)) & 1 == 1;
                }
            }
            (bits_to_ids(&bits), ts)
        }
        _ => (Vec::new(), None),
    }
}

fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let (n, value) = pair.trim().split_once('=')?;
        (n == name).then(|| value.to_string())
    })
}

fn session_cookie(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}; Path=/; Max-Age={SESSION_MAX_AGE}; SameSite=Lax; HttpOnly")
}

fn clear_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; Max-Age=0; SameSite=Lax; HttpOnly")
}

fn clear_progress_cookie() -> String {
    format!("{COOKIE_NAME}=; Path=/; Max-Age=0; SameSite=Lax")
}

/// 读取请求里的牌集合（Cookie，按 id 存）。
fn local_ids(headers: &HeaderMap) -> (Vec<String>, Option<u64>) {
    match read_cookie(headers, COOKIE_NAME) {
        Some(raw) => decode_cookie(&raw),
        None => (Vec::new(), None),
    }
}

/// 读取登录会话（若已登录）。
async fn current_user(state: &AppState, headers: &HeaderMap) -> Option<(i64, String, String, bool)> {
    let pool = state.db.as_ref()?;
    let token = read_cookie(headers, SESSION_COOKIE)?;
    let user = auth::user_from_token(pool, &token).await?;
    Some((user.id, user.username, token, user.is_admin))
}

/// 从数据库读取用户的牌集合。
async fn cloud_ids(pool: &Pool, user_id: i64) -> Vec<String> {
    let Ok(client) = pool.get().await else {
        return Vec::new();
    };
    client
        .query("SELECT card_id FROM card_state WHERE user_id = $1", &[&user_id])
        .await
        .map(|rows| {
            rows.iter()
                .map(|r| r.get::<_, String>("card_id"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

/// 把牌集合写入数据库（覆盖式）。
async fn cloud_save(pool: &Pool, user_id: i64, ids: &[String]) -> Result<(), String> {
    let client = pool.get().await.map_err(|e| e.to_string())?;
    client
        .execute("DELETE FROM card_state WHERE user_id = $1", &[&user_id])
        .await
        .map_err(|e| e.to_string())?;
    for id in ids {
        if card_ids().iter().any(|c| c == id) {
            client
                .execute(
                    "INSERT INTO card_state (user_id, card_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                    &[&user_id, &id],
                )
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn build_response(
    ids: Vec<String>,
    updated_at: Option<u64>,
    source: &'static str,
    user: Option<String>,
    is_admin: bool,
    cloud_collected: Option<Vec<String>>,
) -> StateResponse {
    let total = card_ids().iter().filter(|id| !is_box(id)).count();
    let count = ids.iter().filter(|id| !is_box(id)).count();
    let box_owned = ids.iter().any(|id| is_box(id));
    // 云端与当前展示的进度不一致时提示用户选择用哪一份
    let cloud_differs = cloud_collected
        .as_ref()
        .map(|c| {
            let mut a = ids.clone();
            let mut b = c.clone();
            a.sort();
            b.sort();
            a != b
        })
        .unwrap_or(false);

    StateResponse {
        count,
        complete: total > 0 && count == total,
        box_owned,
        collected: ids,
        total,
        updated_at,
        source,
        user,
        is_admin,
        cloud_differs,
        cloud_collected,
    }
}

// ---------------------------------------------------------------- API: cards

async fn get_cards(State(state): State<AppState>) -> Json<Value> {
    Json(state.catalog.clone())
}

// ---------------------------------------------------------------- API: state

async fn get_state(State(state): State<AppState>, headers: HeaderMap) -> Json<StateResponse> {
    let (local_ids, ts) = local_ids(&headers);
    let user = current_user(&state, &headers).await;

    match &user {
        Some((uid, username, _, is_admin)) => {
            let pool = state.db.as_ref().unwrap();
            let cloud = cloud_ids(pool, *uid).await;
            // 云端有数据 -> 以云端为准；云端为空但本地有 -> 先用本地，并提示两者不一致
            let (ids, source) = if !cloud.is_empty() {
                (cloud.clone(), "cloud")
            } else if !local_ids.is_empty() {
                (local_ids.clone(), "local")
            } else {
                (cloud.clone(), "cloud")
            };
            Json(build_response(
                ids,
                ts,
                source,
                Some(username.clone()),
                *is_admin,
                Some(cloud),
            ))
        }
        None => Json(build_response(local_ids, ts, "local", None, false, None)),
    }
}

// ---------------------------------------------------------------- API: toggle

async fn toggle_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ToggleRequest>,
) -> impl IntoResponse {
    if !card_ids().iter().any(|id| *id == body.id) {
        return (
            StatusCode::BAD_REQUEST,
            HeaderMap::new(),
            Json(json!({ "error": "unknown card id" })),
        );
    }

    let user = current_user(&state, &headers).await;
    let (mut ids, _ts) = local_ids(&headers);

    // 已登录时以云端为基准做切换，并同时写回 Cookie
    if let Some((uid, _, _, _)) = &user {
        let pool = state.db.as_ref().unwrap();
        ids = cloud_ids(pool, *uid).await;
    }

    if let Some(pos) = ids.iter().position(|id| *id == body.id) {
        ids.remove(pos);
    } else {
        ids.push(body.id.clone());
    }
    let ids = normalize_ids(ids);
    let new_ts = now_unix();

    let mut headers_out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&ids_to_cookie(&ids, new_ts)) {
        headers_out.insert(header::SET_COOKIE, v);
    }

    if let Some((uid, username, _, is_admin)) = &user {
        let pool = state.db.as_ref().unwrap();
        if let Err(e) = cloud_save(pool, *uid, &ids).await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                headers_out,
                Json(json!({ "error": e })),
            );
        }
        return (
            StatusCode::OK,
            headers_out,
            Json(serde_json::to_value(build_response(
                ids.clone(),
                Some(new_ts),
                "cloud",
                Some(username.clone()),
                *is_admin,
                Some(ids),
            ))
            .unwrap()),
        );
    }

    (
        StatusCode::OK,
        headers_out,
        Json(serde_json::to_value(build_response(ids, Some(new_ts), "local", None, false, None)).unwrap()),
    )
}

// ---------------------------------------------------------------- API: set

async fn set_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SetRequest>,
) -> impl IntoResponse {
    let ids = normalize_ids(body.ids.iter().cloned());
    let ts = now_unix();

    let mut headers_out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&ids_to_cookie(&ids, ts)) {
        headers_out.insert(header::SET_COOKIE, v);
    }

    if let Some((uid, username, _, is_admin)) = current_user(&state, &headers).await {
        let pool = state.db.as_ref().unwrap();
        if let Err(e) = cloud_save(pool, uid, &ids).await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                headers_out,
                Json(json!({ "error": e })),
            );
        }
        return (
            StatusCode::OK,
            headers_out,
            Json(serde_json::to_value(build_response(
                ids.clone(),
                Some(ts),
                "cloud",
                Some(username),
                is_admin,
                Some(ids),
            ))
            .unwrap()),
        );
    }

    (
        StatusCode::OK,
        headers_out,
        Json(serde_json::to_value(build_response(ids, Some(ts), "local", None, false, None)).unwrap()),
    )
}

// ---------------------------------------------------------------- API: reset

async fn reset_state(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let mut headers_out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&clear_progress_cookie()) {
        headers_out.insert(header::SET_COOKIE, v);
    }
    if let Some((uid, username, _, is_admin)) = current_user(&state, &headers).await {
        let pool = state.db.as_ref().unwrap();
        let _ = cloud_save(pool, uid, &[]).await;
        return (
            StatusCode::OK,
            headers_out,
            Json(serde_json::to_value(build_response(
                Vec::new(),
                None,
                "cloud",
                Some(username),
                is_admin,
                Some(Vec::new()),
            ))
            .unwrap()),
        );
    }

    (
        StatusCode::OK,
        headers_out,
        Json(serde_json::to_value(build_response(Vec::new(), None, "local", None, false, None)).unwrap()),
    )
}

// ---------------------------------------------------------------- API: auth

async fn register(
    State(state): State<AppState>,
    Json(body): Json<Credentials>,
) -> impl IntoResponse {
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderMap::new(),
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    match auth::register(pool, &body.username, &body.password).await {
        Ok((user, token)) => {
            let mut headers_out = HeaderMap::new();
            if let Ok(v) = header::HeaderValue::from_str(&session_cookie(&token)) {
                headers_out.insert(header::SET_COOKIE, v);
            }
            (
                StatusCode::OK,
                headers_out,
                Json(json!({ "ok": true, "user": user.username, "isAdmin": user.is_admin })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            HeaderMap::new(),
            Json(json!({ "error": e })),
        ),
    }
}

async fn login(
    State(state): State<AppState>,
    Json(body): Json<Credentials>,
) -> impl IntoResponse {
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderMap::new(),
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    match auth::login(pool, &body.username, &body.password).await {
        Ok((user, token)) => {
            let mut headers_out = HeaderMap::new();
            if let Ok(v) = header::HeaderValue::from_str(&session_cookie(&token)) {
                headers_out.insert(header::SET_COOKIE, v);
            }
            (
                StatusCode::OK,
                headers_out,
                Json(json!({ "ok": true, "user": user.username, "isAdmin": user.is_admin })),
            )
        }
        Err(e) => (
            StatusCode::UNAUTHORIZED,
            HeaderMap::new(),
            Json(json!({ "error": e })),
        ),
    }
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some((_, _, token, _)) = current_user(&state, &headers).await {
        if let Some(pool) = state.db.as_ref() {
            auth::logout(pool, &token).await;
        }
    }
    let mut headers_out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&clear_session_cookie()) {
        headers_out.insert(header::SET_COOKIE, v);
    }
    (StatusCode::OK, headers_out, Json(json!({ "ok": true })))
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    match current_user(&state, &headers).await {
        Some((_, username, _, is_admin)) => {
            Json(json!({ "user": username, "isAdmin": is_admin }))
        }
        None => Json(json!({ "user": Value::Null, "isAdmin": false })),
    }
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ChangePasswordRequest>,
) -> impl IntoResponse {
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderMap::new(),
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Some((uid, _, token, _)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            HeaderMap::new(),
            Json(json!({ "error": "请先登录" })),
        );
    };
    match auth::change_password(pool, uid, &body.old_password, &body.new_password, &token).await {
        Ok(()) => (StatusCode::OK, HeaderMap::new(), Json(json!({ "ok": true }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            HeaderMap::new(),
            Json(json!({ "error": e })),
        ),
    }
}

/// 把本地（Cookie）进度上传到云端，覆盖云端数据。
async fn sync_to_cloud(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderMap::new(),
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Some((uid, username, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            HeaderMap::new(),
            Json(json!({ "error": "请先登录" })),
        );
    };
    let (ids, _) = local_ids(&headers);
    if let Err(e) = cloud_save(pool, uid, &ids).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            HeaderMap::new(),
            Json(json!({ "error": e })),
        );
    }
    (
        StatusCode::OK,
        HeaderMap::new(),
        Json(serde_json::to_value(build_response(
            ids.clone(),
            Some(now_unix()),
            "cloud",
            Some(username),
            is_admin,
            Some(ids),
        ))
        .unwrap()),
    )
}

/// 把云端进度下载到本地（覆盖 Cookie）。
async fn sync_from_cloud(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            HeaderMap::new(),
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Some((uid, username, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            HeaderMap::new(),
            Json(json!({ "error": "请先登录" })),
        );
    };
    let ids = normalize_ids(cloud_ids(pool, uid).await);
    let ts = now_unix();
    let mut headers_out = HeaderMap::new();
    if let Ok(v) = header::HeaderValue::from_str(&ids_to_cookie(&ids, ts)) {
        headers_out.insert(header::SET_COOKIE, v);
    }
    (
        StatusCode::OK,
        headers_out,
        Json(serde_json::to_value(build_response(
            ids.clone(),
            Some(ts),
            "cloud",
            Some(username),
            is_admin,
            Some(ids),
        ))
        .unwrap()),
    )
}

// ---------------------------------------------------------------- API: admin

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AdminUser {
    id: i64,
    username: String,
    is_admin: bool,
    card_count: i64,
    created_at: String,
    /// 是否是环境变量指定的受保护管理员
    protected: bool,
}

/// 管理员列表（仅管理员可访问）。
/// `scope=admins`（默认）只返回管理员；`scope=users` 只返回普通用户；`scope=all` 返回全部。
#[derive(Deserialize)]
struct AdminUsersQuery {
    #[serde(default)]
    scope: String,
}

async fn admin_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<AdminUsersQuery>,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Ok(client) = pool.get().await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "数据库不可用" })),
        );
    };
    let sql = match q.scope.as_str() {
        "users" => {
            "SELECT u.id, u.username, u.is_admin,
                    (SELECT count(*)::bigint FROM card_state c WHERE c.user_id = u.id AND c.card_id <> 'box') AS card_count,
                    to_char(u.created_at, 'YYYY-MM-DD HH24:MI') AS created_at
             FROM users u WHERE u.is_admin = false ORDER BY u.created_at DESC"
        }
        "all" => {
            "SELECT u.id, u.username, u.is_admin,
                    (SELECT count(*)::bigint FROM card_state c WHERE c.user_id = u.id AND c.card_id <> 'box') AS card_count,
                    to_char(u.created_at, 'YYYY-MM-DD HH24:MI') AS created_at
             FROM users u ORDER BY u.is_admin DESC, u.created_at DESC"
        }
        // 默认只返回管理员
        _ => {
            "SELECT u.id, u.username, u.is_admin,
                    (SELECT count(*)::bigint FROM card_state c WHERE c.user_id = u.id AND c.card_id <> 'box') AS card_count,
                    to_char(u.created_at, 'YYYY-MM-DD HH24:MI') AS created_at
             FROM users u WHERE u.is_admin = true ORDER BY u.created_at DESC"
        }
    };
    let rows = client.query(sql, &[]).await;

    let Ok(rows) = rows else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "查询失败" })),
        );
    };
    let users: Vec<AdminUser> = rows
        .iter()
        .map(|r| AdminUser {
            id: r.get("id"),
            username: r.get("username"),
            is_admin: r.get("is_admin"),
            card_count: r.get("card_count"),
            created_at: r.get("created_at"),
            protected: r.get::<_, String>("username") == state.protected_admin,
        })
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "users": users, "scope": q.scope, "protectedAdmin": state.protected_admin })),
    )
}

/// 读取某个用户的牌数据（管理员）。
async fn admin_user_cards(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(user_id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let ids = cloud_ids(pool, user_id).await;
    let mut username = String::new();
    if let Ok(client) = pool.get().await {
        if let Ok(Some(row)) = client
            .query_opt("SELECT username FROM users WHERE id = $1", &[&user_id])
            .await
        {
            username = row.get("username");
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "userId": user_id, "username": username, "collected": ids })),
    )
}

/// 管理员重置某个用户的进度。
async fn admin_reset_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(user_id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    match cloud_save(pool, user_id, &[]).await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))),
    }
}

/// 管理员删除某个用户。
async fn admin_delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(user_id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Ok(client) = pool.get().await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "数据库不可用" })),
        );
    };
    // 环境变量指定的受保护管理员不可删除
    let target_name: Option<String> = client
        .query_opt("SELECT username FROM users WHERE id = $1", &[&user_id])
        .await
        .ok()
        .flatten()
        .map(|r| r.get("username"));
    if let Some(name) = &target_name {
        if *name == state.protected_admin {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("{name} 是环境变量指定的管理员，不能删除") })),
            );
        }
    }
    match client
        .execute("DELETE FROM users WHERE id = $1", &[&user_id])
        .await
    {
        Ok(_) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))),
    }
}

/// 管理员重置某个用户的密码。
async fn admin_reset_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(user_id): axum::extract::Path<i64>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let new_password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    if new_password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "密码至少 6 位" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Ok(client) = pool.get().await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "数据库不可用" })),
        );
    };
    let hash = match auth::hash_password(new_password) {
        Ok(h) => h,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
        }
    };
    if let Err(e) = client
        .execute("UPDATE users SET password_hash = $1 WHERE id = $2", &[&hash, &user_id])
        .await
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        );
    }
    // 重置密码后让该用户所有会话失效
    let _ = client
        .execute("DELETE FROM sessions WHERE user_id = $1", &[&user_id])
        .await;
    (StatusCode::OK, Json(json!({ "ok": true })))
}

/// 管理员开关某个用户的管理员权限。
async fn admin_set_admin(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(user_id): axum::extract::Path<i64>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let Some((my_id, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let make_admin = body
        .get("isAdmin")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Ok(client) = pool.get().await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "数据库不可用" })),
        );
    };
    // 环境变量指定的管理员始终保持管理员权限
    let target_name: Option<String> = client
        .query_opt("SELECT username FROM users WHERE id = $1", &[&user_id])
        .await
        .ok()
        .flatten()
        .map(|r| r.get("username"));
    if let Some(name) = &target_name {
        if *name == state.protected_admin && !make_admin {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("{name} 是环境变量指定的管理员，不能取消管理员权限") })),
            );
        }
    }
    if user_id == my_id && !make_admin {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "不能取消自己的管理员权限" })),
        );
    }
    match client
        .execute(
            "UPDATE users SET is_admin = $1 WHERE id = $2",
            &[&make_admin, &user_id],
        )
        .await
    {
        Ok(_) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))),
    }
}

/// 站点统计（管理员）。
async fn admin_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some((_, _, _, is_admin)) = current_user(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "请先登录" })),
        );
    };
    if !is_admin {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "需要管理员权限" })),
        );
    }
    let Some(pool) = state.db.as_ref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "云端存储未启用" })),
        );
    };
    let Ok(client) = pool.get().await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "数据库不可用" })),
        );
    };
    let users: i64 = client
        .query_one("SELECT count(*) FROM users", &[])
        .await
        .map(|r| r.get(0))
        .unwrap_or(0);
    let admins: i64 = client
        .query_one("SELECT count(*) FROM users WHERE is_admin = true", &[])
        .await
        .map(|r| r.get(0))
        .unwrap_or(0);
    let sessions: i64 = client
        .query_one("SELECT count(*) FROM sessions WHERE expires_at > now()", &[])
        .await
        .map(|r| r.get(0))
        .unwrap_or(0);
    let card_rows: i64 = client
        .query_one("SELECT count(*) FROM card_state", &[])
        .await
        .map(|r| r.get(0))
        .unwrap_or(0);
    let completed: i64 = client
        .query_one(
            "SELECT count(*) FROM (
               SELECT user_id FROM card_state
               WHERE card_id <> 'box'
               GROUP BY user_id HAVING count(DISTINCT card_id) >= 54
             ) t",
            &[],
        )
        .await
        .map(|r| r.get(0))
        .unwrap_or(0);
    (
        StatusCode::OK,
        Json(json!({
            "users": users,
            "admins": admins,
            "sessions": sessions,
            "cardRows": card_rows,
            "completed": completed,
        })),
    )
}

// ---------------------------------------------------------------- bootstrap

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
    let db = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => match db::init(&url).await {
            Ok(pool) => {
                println!("[asala-cardbox] connected to PostgreSQL");
                let admin_user = std::env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".into());
                let admin_pass = std::env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "admin".into());
                match db::ensure_admin(&pool, &admin_user, &admin_pass).await {
                    Ok(()) => println!("[asala-cardbox] admin account ready: {admin_user}"),
                    Err(e) => eprintln!("[asala-cardbox] ensure_admin failed: {e}"),
                }
                Some(pool)
            }
            Err(e) => {
                eprintln!("[asala-cardbox] DB init failed: {e}");
                None
            }
        },
        _ => {
            println!("[asala-cardbox] DATABASE_URL not set, running in local-only mode");
            None
        }
    };

    // 定期清理过期会话
    if let Some(pool) = db.clone() {
        let p = pool.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                db::purge_expired(&p).await;
            }
        });
    }

    let protected_admin = std::env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".into());
    let state = AppState {
        catalog: catalog_snapshot(),
        static_dir: find_static_dir(),
        db,
        protected_admin,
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
        .route("/reset", post(reset_state))
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/password", post(change_password))
        .route("/sync/to-cloud", post(sync_to_cloud))
        .route("/sync/from-cloud", post(sync_from_cloud))
        .route("/admin/users", get(admin_users))
        .route("/admin/stats", get(admin_stats))
        .route("/admin/users/{id}/cards", get(admin_user_cards))
        .route("/admin/users/{id}/reset", post(admin_reset_user))
        .route("/admin/users/{id}/delete", post(admin_delete_user))
        .route("/admin/users/{id}/password", post(admin_reset_password))
        .route("/admin/users/{id}/admin", post(admin_set_admin));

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
