//! Endpoints that drive a lab instead of being part of it.
//!
//! They need a header that a web page cannot send to another origin without permission, so a
//! website cannot reset a running lab.

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};

/// Header that every control request must carry, with any value.
pub const HEADER: &str = "x-rawbyte-lab";

/// A lab that can return to its starting state.
pub trait Reset: Send + Sync + 'static {
    /// Restores the exact state the lab had when it started.
    fn reset(&self);
}

/// Routes for `/__lab/health` and `/__lab/reset`.
pub fn routes<L: Reset>(lab: Arc<L>) -> Router {
    require_header(
        Router::new()
            .route("/__lab/health", get(|| async { "ok\n" }))
            .route("/__lab/reset", post(reset::<L>))
            .with_state(lab),
    )
}

/// Refuses requests to these routes that lack [`HEADER`].
pub fn require_header(routes: Router) -> Router {
    routes.route_layer(middleware::from_fn(check))
}

async fn reset<L: Reset>(State(lab): State<Arc<L>>) -> StatusCode {
    lab.reset();
    StatusCode::NO_CONTENT
}

async fn check(request: Request, next: Next) -> Response {
    if request.headers().contains_key(HEADER) {
        next.run(request).await
    } else {
        (
            StatusCode::FORBIDDEN,
            "Control requests need the x-rawbyte-lab header.\n",
        )
            .into_response()
    }
}
