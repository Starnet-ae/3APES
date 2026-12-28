//! Environment readers and guest secret-file interface.
use std::env;

pub fn envval(k: &str, default: &str) -> String {
    env::var(k).unwrap_or_else(|_| default.into())
}
pub fn flag(k: &str) -> bool {
    envval(k, "false") == "true"
}
pub fn read_secret(env_name: &str) -> anyhow::Result<String> {
    let path = env::var(env_name)?;
    let v = std::fs::read_to_string(path)?;
    anyhow::ensure!(
        !v.trim().is_empty() && v.len() <= 8192,
        "invalid secret file"
    );
    Ok(v.trim().to_string())
}
