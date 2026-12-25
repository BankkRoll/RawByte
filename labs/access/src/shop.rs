//! Product and order search on an in-memory SQLite database.
//!
//! The vulnerable twin builds two queries from text. The database holds invented rows, lives in
//! memory, and cannot attach a file, change a row or run for long, so an injected query can do
//! nothing except read those rows.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicU32, Ordering},
};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::state::Lab;

const SEED: &str = "
    CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT, category TEXT, hidden INTEGER);
    INSERT INTO products VALUES
        (1, 'Desk lamp', 'lamps', 0),
        (2, 'Floor lamp', 'lamps', 0),
        (3, 'Office chair', 'chairs', 0),
        (4, 'RAWBYTE-HIDDEN-PRODUCT', 'unreleased', 1);
    CREATE TABLE orders (id INTEGER PRIMARY KEY, number TEXT, item TEXT);
    INSERT INTO orders VALUES (1, 'A-100', 'Desk lamp'), (2, 'A-101', 'Office chair');
";

/// The progress hook runs once per this many database steps.
const STEPS_PER_TICK: i32 = 1_000;
/// Far above any honest query on these tables, and still only a moment of work.
const MAX_TICKS: u32 = 2_000;
const MAX_VALUE_BYTES: i32 = 100_000;

#[derive(Debug)]
pub(crate) struct Shop {
    database: Mutex<Connection>,
    ticks: Arc<AtomicU32>,
}

impl Shop {
    pub(crate) fn new() -> Result<Self, rusqlite::Error> {
        let mut database = Connection::open_in_memory()?;
        database.execute_batch(SEED)?;
        database.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
        database.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE_BYTES)?;
        // SECURITY: injected SQL may read the two tables and nothing else.
        database.authorizer(Some(|context: AuthContext<'_>| match context.action {
            AuthAction::Select
            | AuthAction::Read { .. }
            | AuthAction::Function { .. }
            | AuthAction::Recursive => Authorization::Allow,
            _ => Authorization::Deny,
        }))?;
        let ticks = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&ticks);
        database.progress_handler(
            STEPS_PER_TICK,
            Some(move || counter.fetch_add(1, Ordering::Relaxed) >= MAX_TICKS),
        )?;
        Ok(Self {
            database: Mutex::new(database),
            ticks,
        })
    }

    /// Runs a query that returns two columns: a number and a text.
    fn query(&self, sql: &str, values: &[&str]) -> Result<Vec<(i64, String)>, rusqlite::Error> {
        let database = self.database.lock().unwrap_or_else(PoisonError::into_inner);
        self.ticks.store(0, Ordering::Relaxed);
        let mut statement = database.prepare(sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        rows.collect()
    }
}

pub(crate) fn routes() -> Router<Arc<Lab>> {
    Router::new()
        .route("/api/products", get(list_products))
        .route("/api/products/lookup", get(look_up_product))
        .route("/api/products/suggest", get(suggest_product))
        .route("/api/orders", get(find_order))
}

#[derive(Deserialize)]
struct Category {
    #[serde(default)]
    category: String,
}

/// Database errors look like an empty result here, so only a true or false answer leaks.
async fn list_products(
    State(lab): State<Arc<Lab>>,
    Query(Category { category }): Query<Category>,
) -> Json<Value> {
    let rows = if lab.mode.is_vulnerable() {
        let sql = format!(
            "SELECT id, name FROM products WHERE hidden = 0 AND category = '{category}' ORDER BY id"
        );
        lab.shop.query(&sql, &[])
    } else {
        lab.shop.query(
            "SELECT id, name FROM products WHERE hidden = 0 AND category = ?1 ORDER BY id",
            &[&category],
        )
    };
    let items = rows.unwrap_or_default().into_iter();
    Json(
        items
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect(),
    )
}

#[derive(Deserialize)]
struct OrderNumber {
    #[serde(default)]
    number: String,
}

async fn find_order(
    State(lab): State<Arc<Lab>>,
    Query(OrderNumber { number }): Query<OrderNumber>,
) -> (StatusCode, Json<Value>) {
    let rows = if lab.mode.is_vulnerable() {
        let sql = format!("SELECT id, item FROM orders WHERE number = '{number}'");
        lab.shop.query(&sql, &[])
    } else {
        lab.shop
            .query("SELECT id, item FROM orders WHERE number = ?1", &[&number])
    };
    match rows {
        Ok(rows) => {
            let orders = rows
                .into_iter()
                .map(|(id, item)| json!({ "id": id, "item": item }))
                .collect();
            (StatusCode::OK, Json(orders))
        }
        Err(error) if lab.mode.is_vulnerable() => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("SQLite error: {error}") })),
        ),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "the search failed" })),
        ),
    }
}

#[derive(Deserialize)]
struct Sku {
    #[serde(default)]
    sku: String,
}

/// Refuses a quote before any query runs, with words that resemble a database error.
async fn look_up_product(Query(Sku { sku }): Query<Sku>) -> (StatusCode, Json<Value>) {
    if sku.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        (
            StatusCode::OK,
            Json(json!({ "sku": sku, "in_stock": true })),
        )
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "syntax error: unexpected character in the product code" })),
        )
    }
}

/// Suggests the next product in turn, whatever the input is, so two answers always differ.
async fn suggest_product(State(lab): State<Arc<Lab>>) -> Json<Value> {
    const PRODUCTS: [&str; 3] = ["Desk lamp", "Floor lamp", "Office chair"];
    let mut data = lab.data();
    let pick = PRODUCTS.get(data.suggestions);
    let next = data.suggestions.saturating_add(1);
    data.suggestions = if next < PRODUCTS.len() { next } else { 0 };
    Json(json!({ "suggestion": pick }))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Shop;

    #[test]
    fn injected_sql_cannot_leave_the_two_tables() {
        let shop = Shop::new().unwrap();
        for sql in [
            "ATTACH DATABASE 'rawbyte-lab-escape.db' AS other",
            "VACUUM INTO 'rawbyte-lab-escape.db'",
            "PRAGMA journal_mode = WAL",
            "DELETE FROM products",
            "CREATE TABLE extra (id)",
            "SELECT 1, load_extension('anything')",
        ] {
            assert!(shop.query(sql, &[]).is_err(), "accepted {sql}");
        }
        assert!(!std::path::Path::new("rawbyte-lab-escape.db").exists());
        assert_eq!(
            shop.query("SELECT id, name FROM products", &[])
                .unwrap()
                .len(),
            4
        );
    }

    #[test]
    fn an_endless_query_is_stopped() {
        let (done, finished) = std::sync::mpsc::channel();
        // The query runs on its own thread, so that a missing limit fails this test instead of
        // blocking it.
        std::thread::spawn(move || {
            let shop = Shop::new().unwrap();
            let endless = "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) \
                           SELECT count(*), 'x' FROM n";
            let huge = "SELECT 1, hex(zeroblob(90000000))";
            let is_stopped = shop.query(endless, &[]).is_err() && shop.query(huge, &[]).is_err();
            let still_works = shop.query("SELECT id, name FROM products", &[]).is_ok();
            done.send((is_stopped, still_works)).unwrap();
        });
        let result = finished.recv_timeout(Duration::from_secs(10));
        assert_eq!(result, Ok((true, true)));
    }
}
