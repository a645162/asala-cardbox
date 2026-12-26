use deadpool_postgres::{Config, Pool, Runtime};
use tokio_postgres::NoTls;

pub type Db = Pool;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id            BIGSERIAL PRIMARY KEY,
    username      TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    is_admin      BOOLEAN NOT NULL DEFAULT false,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sessions (
    token      TEXT PRIMARY KEY,
    user_id    BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user_idx ON sessions(user_id);

CREATE TABLE IF NOT EXISTS card_state (
    user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    card_id TEXT NOT NULL,
    PRIMARY KEY (user_id, card_id)
);
"#;

/// Build the pool from `DATABASE_URL` and make sure the schema exists.
pub async fn init(database_url: &str) -> Result<Pool, Box<dyn std::error::Error + Send + Sync>> {
    let mut cfg = Config::new();
    cfg.url = Some(database_url.to_string());
    cfg.pool = Some(deadpool_postgres::PoolConfig::new(8));

    let pool = cfg.create_pool(Some(Runtime::Tokio1), NoTls)?;
    let client = pool.get().await?;
    client.batch_execute(SCHEMA).await?;
    Ok(pool)
}

/// 确保管理员账号存在：环境变量没配就用默认 admin / admin。
pub async fn ensure_admin(
    pool: &Pool,
    username: &str,
    password: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = pool.get().await?;
    let exists: Option<i64> = client
        .query_opt("SELECT id FROM users WHERE username = $1", &[&username])
        .await?
        .map(|r| r.get("id"));
    if exists.is_some() {
        // 已存在则确保它仍然是管理员
        client
            .execute("UPDATE users SET is_admin = true WHERE username = $1", &[&username])
            .await?;
        return Ok(());
    }
    let hash = crate::auth::hash_password(password)?;
    client
        .execute(
            "INSERT INTO users (username, password_hash, is_admin) VALUES ($1, $2, true)",
            &[&username, &hash],
        )
        .await?;
    Ok(())
}

/// Drop expired sessions (called periodically from the server loop).
pub async fn purge_expired(pool: &Pool) {
    if let Ok(client) = pool.get().await {
        let _ = client
            .execute("DELETE FROM sessions WHERE expires_at < now()", &[])
            .await;
    }
}
