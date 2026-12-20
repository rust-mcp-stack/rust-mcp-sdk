use crate::store::TaskStore;
use poem::http::StatusCode;
use poem::web::{Data, Json, Path};
use poem::{handler, IntoResponse, Response};
use serde_json::json;
use std::sync::Arc;

#[handler]
pub async fn list_tasks(store: Data<&Arc<TaskStore>>) -> Response {
    Json(json!({ "tasks": store.list().await })).into_response()
}

#[handler]
pub async fn get_task(id: Path<String>, store: Data<&Arc<TaskStore>>) -> Response {
    match store.get(&id.0).await {
        Some(task) => Json(task).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "task not found" })),
        )
            .into_response(),
    }
}
