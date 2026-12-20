//! Ordinary Warp routes sharing the same `Arc<TaskStore>` as MCP.

use crate::store::TaskStore;
use serde_json::json;
use std::sync::Arc;
use warp::{Filter, Rejection, Reply};

pub fn routes(
    store: Arc<TaskStore>,
) -> impl Filter<Extract = (warp::reply::Response,), Error = Rejection> + Clone {
    let list_store = store.clone();
    let list = warp::get()
        .and(warp::path!("api" / "tasks"))
        .and(warp::path::end())
        .and_then(move || {
            let store = list_store.clone();
            async move {
                let tasks = store.list().await;
                Ok::<_, Rejection>(warp::reply::json(&json!({ "tasks": tasks })).into_response())
            }
        });

    let get_store = store;
    let one = warp::get()
        .and(warp::path!("api" / "tasks" / String))
        .and(warp::path::end())
        .and_then(move |id: String| {
            let store = get_store.clone();
            async move {
                match store.get(&id).await {
                    Some(task) => Ok::<_, Rejection>(warp::reply::json(&task).into_response()),
                    None => Ok(http::Response::builder()
                        .status(http::StatusCode::NOT_FOUND)
                        .header(http::header::CONTENT_TYPE, "application/json")
                        .body(bytes::Bytes::from_static(br#"{"error":"task not found"}"#))
                        .unwrap()
                        .into_response()),
                }
            }
        });

    list.or(one).unify()
}
