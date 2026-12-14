//! SQLite connection policy and additive SQLx migration initialization.
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    SqlitePool,
};
use std::time::Duration;

pub async fn database(path: &str) -> anyhow::Result<SqlitePool> {
    let opt = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let db = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opt)
        .await?;
    sqlx::migrate!().run(&db).await?;
    Ok(db)
}
