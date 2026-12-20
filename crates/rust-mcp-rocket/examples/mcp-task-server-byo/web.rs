use crate::store::TaskStore;
use rocket::http::Status;
use rocket::response::content::RawJson;
use rocket::State;
use serde_json::json;
use std::sync::Arc;

#[rocket::get("/api/tasks")]
pub async fn list_tasks(store: &State<Arc<TaskStore>>) -> RawJson<String> {
    let tasks = store.list().await;
    RawJson(serde_json::to_string(&json!({ "tasks": tasks })).expect("tasks serialize"))
}

#[rocket::get("/api/tasks/<id>")]
pub async fn get_task(id: &str, store: &State<Arc<TaskStore>>) -> (Status, RawJson<String>) {
    match store.get(id).await {
        Some(task) => (
            Status::Ok,
            RawJson(serde_json::to_string(&task).expect("task serialize")),
        ),
        None => (
            Status::NotFound,
            RawJson(r#"{"error":"task not found"}"#.to_string()),
        ),
    }
}

pub fn routes() -> Vec<rocket::Route> {
    rocket::routes![list_tasks, get_task]
}
