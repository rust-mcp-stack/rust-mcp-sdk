use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::json;

use crate::store::NoteStore;

pub fn routes(store: Arc<NoteStore>) -> Router {
    Router::new()
        .route("/api/notes", get(list_notes))
        .route("/api/notes/{id}", get(get_note))
        .with_state(store)
}

async fn list_notes(State(store): State<Arc<NoteStore>>) -> Json<Vec<crate::store::Note>> {
    Json(store.list())
}

async fn get_note(Path(id): Path<String>, State(store): State<Arc<NoteStore>>) -> Response {
    match store.get(&id) {
        Some(note) => Json(note).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("note '{id}' not found") })),
        )
            .into_response(),
    }
}

pub async fn not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}
