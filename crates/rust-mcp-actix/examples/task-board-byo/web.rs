//! Ordinary Actix Web application routes sharing the same `Arc<TaskStore>`.

use crate::store::TaskStore;
use actix_web::{web, HttpResponse};
use std::sync::Arc;

pub async fn list_tasks(store: web::Data<Arc<TaskStore>>) -> HttpResponse {
    let tasks = store.list().await;
    HttpResponse::Ok().json(serde_json::json!({ "tasks": tasks }))
}

pub async fn get_task(path: web::Path<String>, store: web::Data<Arc<TaskStore>>) -> HttpResponse {
    let id = path.into_inner();
    match store.get(&id).await {
        Some(task) => HttpResponse::Ok().json(task),
        None => HttpResponse::NotFound().json(serde_json::json!({ "error": "task not found" })),
    }
}

pub async fn not_found() -> HttpResponse {
    HttpResponse::NotFound().json(serde_json::json!({ "error": "host-404" }))
}

pub fn configure_routes(cfg: &mut web::ServiceConfig, store: Arc<TaskStore>) {
    cfg.service(
        web::scope("/api")
            .app_data(web::Data::new(store))
            .route("/tasks", web::get().to(list_tasks))
            .route("/tasks/{id}", web::get().to(get_task)),
    );
}
