use super::{build_route, store::TaskStore};
use poem::http::StatusCode;
use poem::test::TestClient;
use serde_json::Value;
use std::sync::Arc;

#[tokio::test]
async fn byo_routes_share_state() {
    let client = TestClient::new(build_route(Arc::new(TaskStore::new())));
    client
        .get("/api/tasks")
        .send()
        .await
        .assert_status(StatusCode::OK);
    client
        .get("/health")
        .send()
        .await
        .assert_status(StatusCode::OK);
    client
        .get("/missing")
        .send()
        .await
        .assert_status(StatusCode::NOT_FOUND);
    let body = client
        .get("/api/tasks")
        .send()
        .await
        .0
        .into_body()
        .into_bytes()
        .await
        .unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert!(json["tasks"].is_array());
}
