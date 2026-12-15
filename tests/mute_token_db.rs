//! A mute token mutes end to end, against a real MariaDB: the mute it makes is
//! attributed to the token's name, capped at a month, listed, and removable.
//! Runs only when FLEETWATCH_TEST_DATABASE_URL is set.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use fleetwatch::config::{Config, MUTE_TOKEN_MAX_HOURS};
use fleetwatch::routes;
use fleetwatch::state::AppState;
use tower::ServiceExt;

mod common;

const TOKEN: &str = "mute-token-0123456789abcdef";

fn request(method: &str, path: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn a_mute_token_mutes_as_itself_for_at_most_a_month() {
    let Some((pool, _guard)) = common::setup("mute-token-test").await else {
        return;
    };
    sqlx::query("DELETE FROM mute WHERE source = 'mute-token-test'")
        .execute(&pool)
        .await
        .unwrap();
    let cfg = Config {
        database_url: String::new(),
        bind_addr: "0.0.0.0:0".into(),
        static_dir: None,
        tokens: vec![],
        read_tokens: vec![],
        mute_tokens: vec![("mac".into(), TOKEN.into())],
        raw_retention_days: 30,
        check_retention_days: 400,
        session_secret: "test-session-secret".into(),
        nc_base_url: "https://nc.example".into(),
        nc_client_id: "test-client".into(),
        nc_client_secret: "test-secret".into(),
        nc_redirect_uri: "https://fleetwatch.example/auth/callback".into(),
        dev_login_user: None,
    };
    let app = routes::router(AppState::new(pool, cfg, reqwest::Client::new()));

    let asked_a_year = r#"{"source":"mute-token-test","collector":"c","label":"l","reason":"away","ttl_hours":8760}"#;
    let res = app
        .clone()
        .oneshot(request("POST", "/api/mutes", asked_a_year))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let mute: serde_json::Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(mute["created_by"], "token:mac");
    let at = |k: &str| {
        chrono::DateTime::parse_from_rfc3339(mute[k].as_str().unwrap())
            .unwrap()
            .timestamp()
    };
    assert_eq!(
        at("expires_at") - at("created_at"),
        i64::from(MUTE_TOKEN_MAX_HOURS) * 3600
    );

    let res = app
        .clone()
        .oneshot(request("GET", "/api/mutes", ""))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let id = mute["id"].as_str().unwrap();
    let res = app
        .oneshot(request("DELETE", &format!("/api/mutes/{id}"), ""))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}
