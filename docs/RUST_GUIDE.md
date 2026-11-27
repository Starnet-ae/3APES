# Learn the 3apes Rust Backend — Commented Examples

The production source is split among `src/core.rs`, `src/auth.rs`, `src/models.rs`, `src/billing.rs`, and `src/inference.rs`; read them alongside this tutorial. The following snippets are educational excerpts (some simplified), not exact complete compilable modules.

## 1. What the `type` aliases mean

```rust
// Shorthand for either a normal Rust result or an AppError.
pub type Result<T> = std::result::Result<T, AppError>;

// Example function: returns an integer OR a typed application error.
fn calculate_cost(tokens: i64) -> Result<i64> {
    // Reject invalid negative values.
    if tokens < 0 { return Err(AppError::bad()); }
    // Ok(...) constructs the success variant.
    Ok(tokens * 100)
}
```

A type alias is not a distinct type, only a readable name. `T` is a generic placeholder. `Result<T, E>` is an enum with `Ok(T)` and `Err(E)`.

## 2. Why `&mut *tx` is valid

```rust
// Begin a SQLite transaction; changes don't become permanent until commit.
let mut tx = db.begin().await?;

// Build SQL with a '?' parameter, not string concatenation.
let statement = sqlx::query("UPDATE wallets SET reserved_units=reserved_units+? WHERE user_id=?")
    // Bind first '?' to a signed integer amount.
    .bind(amount)
    // Bind second '?' to the user ID string.
    .bind(user_id);

// '*' dereferences SQLx Transaction to its underlying connection.
// '&mut' temporarily mutably borrows that connection to run the query.
statement.execute(&mut *tx).await?;

// Atomically finalize all writes done through this transaction.
tx.commit().await?;
```

`tx` is a SQLx `Transaction`, not a raw SQLite connection. `*tx` uses the `DerefMut` implementation to reach that connection. `&mut *tx` is a mutable borrow of the connection; it does not commit or move it.

## 3. Enum variants that carry data

```rust
// An enum is a value that can be one of several forms.
enum BillingError {
    // This variant carries no extra data.
    InsufficientCredits,
    // This variant contains an actual sqlx::Error value.
    Database(sqlx::Error),
}

// Pattern matching retrieves the inner error.
fn describe(error: BillingError) {
    // match checks every possible enum variant.
    match error {
        // No payload to extract here.
        BillingError::InsufficientCredits => println!("No funds"),
        // db_error is bound to the stored sqlx::Error payload.
        BillingError::Database(db_error) => println!("DB error: {db_error}"),
    }
}
```

## 4. Atomic prepaid reservation

```rust
// Start a database transaction; keep it short.
let mut tx = db.begin().await?;

// Only reserve if the wallet has at least `amount` available.
let result = sqlx::query(
    "UPDATE wallets SET reserved_units=reserved_units+? \
     WHERE user_id=? AND balance_units-reserved_units>=?"
)
    // Add amount to the reserved balance.
    .bind(amount)
    // Only select the current user's wallet.
    .bind(user_id)
    // Enforce available credit in the same atomic SQL UPDATE.
    .bind(amount)
    // Execute inside THIS transaction.
    .execute(&mut *tx)
    // Yield to the async runtime until SQLite completes; propagate an error.
    .await?;

// A zero result means no row satisfied our conditions.
if result.rows_affected() != 1 { return Err(AppError::payment()); }

// Real implementation also inserts unique inference and reservation records
// using the SAME transaction before commit.
tx.commit().await?;
```

## 5. Tokio and `async` ownership

```rust
// Spawn a task that can outlive the HTTP response handler.
tokio::spawn(async move {
    // `move` transfers owned variables into this task.
    // The task now owns provider streaming and its settlement responsibilities.
    stream_worker(state, upstream, request_id, chat_id, is_chat, channel_sender).await;
});
```

The HTTP response can be dropped when the browser disconnects. The worker detects channel closure, tries to cancel the provider fetch and records unresolved billing rather than assuming a free request. A VM crash requires startup recovery because no Tokio task survives a process restart.

## 6. Security and finance invariants

- `Option<T>` means value or `None`, and `.ok_or_else(...)` converts `None` to a `Result::Err`.
- `.map_err(...)` changes the error type, preserving successful values.
- `?` propagates errors; it does **not** panic. In an uncommitted SQL transaction, dropped transaction state rolls back.
- `SqlitePool` is cheap to clone; SQL transactions must not span provider HTTP waits.
- Signed 64-bit integers are used for USD nanodollars. Multiply using checked 128-bit arithmetic before dividing for cost rounding.
- API key and website session are **different authorization types**, not just different prefixes ending in the same generic `user_id`.
