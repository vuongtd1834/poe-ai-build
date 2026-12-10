//! Per-session MCP server on 127.0.0.1:<random port> (streamable HTTP, JSON responses only;
//! no SSE stream, no server-initiated messages). Runs on its own thread with a single-threaded
//! tokio runtime. Shutdown order (audit A14): revoke (every request 401) -> stop accepting ->
//! forced stop after 2 s; then the job reads the submitted values from the context.

use std::future::IntoFuture;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};

use super::mcp_auth_layer::{check_request, new_token};
use super::mcp_job_context::McpJobContext;
use super::pob_tool_router::handle_message;

const MAX_BODY_BYTES: usize = 64 << 10;
const FORCED_STOP: Duration = Duration::from_secs(2);

struct Shared {
    ctx: Arc<McpJobContext>,
    token: String,
    port: u16,
    revoked: AtomicBool,
}

pub struct McpServerHandle {
    shared: Arc<Shared>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl McpServerHandle {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.shared.port)
    }

    pub fn token(&self) -> &str {
        &self.shared.token
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    /// Revoke the token and stop the server; idempotent.
    pub fn shutdown(&mut self) {
        self.shared.revoked.store(true, Ordering::SeqCst);
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for McpServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn gate(
    State(s): State<Arc<Shared>>,
    headers: HeaderMap,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    match check_request(&headers, &s.token, s.port, s.revoked.load(Ordering::SeqCst)) {
        Ok(()) => next.run(req).await,
        Err(code) => code.into_response(),
    }
}

async fn mcp_post(State(s): State<Arc<Shared>>, body: Bytes) -> Response {
    let Ok(msg) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "invalid JSON").into_response();
    };
    // Batches are not supported (not used by current clients).
    if !msg.is_object() {
        return (StatusCode::BAD_REQUEST, "expected one JSON-RPC message").into_response();
    }
    match handle_message(&s.ctx, &msg) {
        Some(reply) => Json(reply).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Start a server for one session; the token is fresh per session.
pub fn start(ctx: Arc<McpJobContext>) -> Result<McpServerHandle, String> {
    let token = new_token()?;
    let std_listener = std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        .map_err(|e| format!("bind: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    let port = std_listener.local_addr().map_err(|e| e.to_string())?.port();
    let shared = Arc::new(Shared {
        ctx,
        token,
        port,
        revoked: AtomicBool::new(false),
    });
    let app = Router::new()
        .route("/mcp", post(mcp_post))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(axum::middleware::from_fn_with_state(shared.clone(), gate))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(shared.clone());
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("mcp-server".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
                    return;
                };
                let stopping = Arc::new(tokio::sync::Notify::new());
                let signal = Arc::clone(&stopping);
                let serve = axum::serve(listener, app)
                    .with_graceful_shutdown(async move { signal.notified().await })
                    .into_future();
                let mut serve = std::pin::pin!(serve);
                // Serve until stop is requested (review C1: the forced-stop budget must start
                // at shutdown, not at startup) ...
                tokio::select! {
                    _ = &mut serve => return,
                    _ = stop_rx => {}
                }
                // ... then let in-flight requests finish, at most FORCED_STOP.
                stopping.notify_one();
                let _ = tokio::time::timeout(FORCED_STOP, serve).await;
            });
        })
        .map_err(|e| e.to_string())?;
    Ok(McpServerHandle {
        shared,
        stop: Some(stop_tx),
        thread: Some(thread),
    })
}
