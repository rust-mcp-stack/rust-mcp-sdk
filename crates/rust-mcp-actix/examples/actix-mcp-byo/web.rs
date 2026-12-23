//! Ordinary Actix Web routes that share the note store with MCP.

use std::sync::Arc;

use actix_web::{get, web, HttpResponse, Responder};
use serde_json::json;

use crate::store::NoteStore;

pub fn configure_routes(cfg: &mut web::ServiceConfig, store: Arc<NoteStore>) {
    cfg.app_data(web::Data::new(store))
        .service(list_notes)
        .service(get_note);
}

#[get("/api/notes")]
async fn list_notes(store: web::Data<Arc<NoteStore>>) -> impl Responder {
    HttpResponse::Ok().json(store.list())
}

#[get("/api/notes/{id}")]
async fn get_note(store: web::Data<Arc<NoteStore>>, id: web::Path<String>) -> impl Responder {
    let id = id.into_inner();
    match store.get(&id) {
        Some(note) => HttpResponse::Ok().json(note),
        None => HttpResponse::NotFound().json(json!({ "error": format!("note '{id}' not found") })),
    }
}

pub async fn not_found() -> impl Responder {
    HttpResponse::NotFound().json(json!({ "error": "not found" }))
}
