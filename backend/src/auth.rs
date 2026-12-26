use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use deadpool_postgres::Pool;
use rand_core::OsRng;
use tokio_postgres::Row;

pub const SESSION_COOKIE: &str = "asala_session";
pub const SESSION_MAX_AGE: u64 = 60 * 60 * 24 * 30; // 30 days

pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
}

pub fn hash_password(password: &str) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| format!("hash error: {e}"))?;
    Ok(hash.to_string())
}

fn verify_password(password: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// 32 random bytes -> hex token.
fn random_token() -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).map_err(|e| format!("random error: {e}"))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

pub async fn register(
    pool: &Pool,
    username: &str,
    password: &str,
) -> Result<(UserInfo, String), String> {
    let username = username.trim();
    if username.len() < 2 || username.len() > 32 {
        return Err("用户名需为 2–32 个字符".into());
    }
    if !username
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c.is_ascii_punctuation())
    {
        return Err("用户名只能包含字母、数字、下划线、连字符等常见字符".into());
    }
    if password.len() < 6 {
        return Err("密码至少 6 位".into());
    }
    if password.len() > 128 {
        return Err("密码过长".into());
    }

    let hash = hash_password(password).map_err(|e| e.to_string())?;
    let client = pool.get().await.map_err(|e| e.to_string())?;

    let inserted = client
        .query_opt(
            "INSERT INTO users (username, password_hash) VALUES ($1, $2)
             ON CONFLICT (username) DO NOTHING
             RETURNING id, username",
            &[&username, &hash],
        )
        .await
        .map_err(|e| e.to_string())?;

    let Some(row) = inserted else {
        return Err("用户名已被占用".into());
    };
    let user = UserInfo {
        id: row.get("id"),
        username: row.get("username"),
        is_admin: false,
    };
    let token = create_session(pool, user.id).await?;
    Ok((user, token))
}

pub async fn login(
    pool: &Pool,
    username: &str,
    password: &str,
) -> Result<(UserInfo, String), String> {
    let client = pool.get().await.map_err(|e| e.to_string())?;
    let row = client
        .query_opt(
            "SELECT id, username, password_hash, is_admin FROM users WHERE username = $1",
            &[&username.trim()],
        )
        .await
        .map_err(|e| e.to_string())?;

    let Some(row) = row else {
        // 统一错误信息，避免暴露用户名是否存在
        return Err("用户名或密码不正确".into());
    };
    let hash: String = row.get("password_hash");
    if !verify_password(password, &hash) {
        return Err("用户名或密码不正确".into());
    }
    let user = UserInfo {
        id: row.get("id"),
        username: row.get("username"),
        is_admin: row.get("is_admin"),
    };
    let token = create_session(pool, user.id).await?;
    Ok((user, token))
}

pub async fn create_session(pool: &Pool, user_id: i64) -> Result<String, String> {
    let token = random_token().map_err(|e| e.to_string())?;
    let client = pool.get().await.map_err(|e| e.to_string())?;
    client
        .execute(
            "INSERT INTO sessions (token, user_id, expires_at)
             VALUES ($1, $2, now() + interval '30 days')",
            &[&token, &user_id],
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(token)
}

/// Look up the user behind a session token, dropping it if expired.
pub async fn user_from_token(pool: &Pool, token: &str) -> Option<UserInfo> {
    let client = pool.get().await.ok()?;
    let row: Option<Row> = client
        .query_opt(
            "SELECT u.id, u.username, u.is_admin FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token = $1 AND s.expires_at > now()",
            &[&token],
        )
        .await
        .ok()
        .flatten();
    let Some(row) = row else { return None };
    Some(UserInfo {
        id: row.get("id"),
        username: row.get("username"),
        is_admin: row.get("is_admin"),
    })
}

pub async fn logout(pool: &Pool, token: &str) {
    if let Ok(client) = pool.get().await {
        let _ = client.execute("DELETE FROM sessions WHERE token = $1", &[&token]).await;
    }
}

/// Change password; invalidates every other session of the user.
pub async fn change_password(
    pool: &Pool,
    user_id: i64,
    old_password: &str,
    new_password: &str,
    keep_token: &str,
) -> Result<(), String> {
    if new_password.len() < 6 {
        return Err("新密码至少 6 位".into());
    }
    if new_password.len() > 128 {
        return Err("新密码过长".into());
    }
    let client = pool.get().await.map_err(|e| e.to_string())?;
    let row = client
        .query_opt(
            "SELECT password_hash FROM users WHERE id = $1",
            &[&user_id],
        )
        .await
        .map_err(|e| e.to_string())?
        .ok_or("用户不存在")?;
    let hash: String = row.get("password_hash");
    if !verify_password(old_password, &hash) {
        return Err("原密码不正确".into());
    }
    let new_hash = hash_password(new_password).map_err(|e| e.to_string())?;
    client
        .execute(
            "UPDATE users SET password_hash = $1 WHERE id = $2",
            &[&new_hash, &user_id],
        )
        .await
        .map_err(|e| e.to_string())?;
    // 其他设备的登录状态全部失效，只保留当前会话
    client
        .execute(
            "DELETE FROM sessions WHERE user_id = $1 AND token <> $2",
            &[&user_id, &keep_token],
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
