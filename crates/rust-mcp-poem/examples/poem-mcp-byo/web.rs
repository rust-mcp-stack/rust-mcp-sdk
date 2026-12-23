use std::sync::Arc;

use poem::http::StatusCode;
use poem::web::{Data, Json, Path};
use poem::{handler, IntoResponse, Response};
use serde_json::json;

use crate::store::NoteStore;

#[handler]
pub async fn list_notes(store: Data<&Arc<NoteStore>>) -> Response {
    Json(store.list()).into_response()
}

#[handler]
pub async fn get_note(id: Path<String>, store: Data<&Arc<NoteStore>>) -> Response {
    match store.get(&id.0) {
        Some(note) => Json(note).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("note '{}' not found", id.0) })),
        )
            .into_response(),
    }
}
