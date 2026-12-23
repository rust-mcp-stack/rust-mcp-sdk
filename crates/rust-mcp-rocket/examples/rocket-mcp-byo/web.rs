use std::sync::Arc;

use rocket::http::Status;
use rocket::response::content::RawJson;
use rocket::State;
use serde_json::json;

use crate::store::NoteStore;

#[rocket::get("/api/notes")]
pub async fn list_notes(store: &State<Arc<NoteStore>>) -> RawJson<String> {
    RawJson(serde_json::to_string(&store.list()).expect("notes serialize"))
}

#[rocket::get("/api/notes/<id>")]
pub async fn get_note(id: &str, store: &State<Arc<NoteStore>>) -> (Status, RawJson<String>) {
    match store.get(id) {
        Some(note) => (
            Status::Ok,
            RawJson(serde_json::to_string(&note).expect("note serialize")),
        ),
        None => (
            Status::NotFound,
            RawJson(
                serde_json::to_string(&json!({ "error": format!("note '{id}' not found") }))
                    .expect("404 payload serializes"),
            ),
        ),
    }
}

#[rocket::catch(404)]
pub async fn not_found() -> (Status, RawJson<String>) {
    (
        Status::NotFound,
        RawJson(r#"{"error":"not found"}"#.to_string()),
    )
}

pub fn routes() -> Vec<rocket::Route> {
    rocket::routes![list_notes, get_note]
}

pub fn catchers() -> Vec<rocket::Catcher> {
    rocket::catchers![not_found]
}
