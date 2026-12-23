use std::sync::Arc;

use serde_json::json;
use warp::{Filter, Rejection, Reply};

use crate::store::NoteStore;

pub fn routes(
    store: Arc<NoteStore>,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    let list_store = store.clone();
    let list = warp::get()
        .and(warp::path!("api" / "notes"))
        .and(warp::path::end())
        .and_then(move || {
            let store = list_store.clone();
            async move { Ok::<_, Rejection>(warp::reply::json(&store.list()).into_response()) }
        });

    let get_store = store;
    let one = warp::get()
        .and(warp::path!("api" / "notes" / String))
        .and(warp::path::end())
        .and_then(move |id: String| {
            let store = get_store.clone();
            async move {
                match store.get(&id) {
                    Some(note) => Ok::<_, Rejection>(warp::reply::json(&note).into_response()),
                    None => {
                        let body = serde_json::to_vec(&json!({
                            "error": format!("note '{id}' not found")
                        }))
                        .expect("404 payload serializes");
                        Ok(http::Response::builder()
                            .status(http::StatusCode::NOT_FOUND)
                            .header(http::header::CONTENT_TYPE, "application/json")
                            .body(bytes::Bytes::from(body))
                            .expect("404 response is valid")
                            .into_response())
                    }
                }
            }
        });

    list.or(one).unify()
}
