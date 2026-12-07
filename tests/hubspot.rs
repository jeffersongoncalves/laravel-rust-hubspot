use std::time::Duration;

use laravel::config::Env;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_rust_hubspot::{Hubspot, HubspotConfig, HubspotError};
use serde_json::{Value, json};

fn hubspot(retry_times: u32) -> Hubspot {
    Hubspot::new(HubspotConfig {
        token: "pat-1".into(),
        retry_times,
        retry_delay: Duration::from_millis(1),
        ..HubspotConfig::default()
    })
}

fn app() -> Application {
    Application::configure()
        .replace_env(Env::default())
        .create()
}

#[tokio::test]
async fn calls_the_api() {
    app()
        .scope(async || {
            let http = client::fake().with("*", json!({ "id": "1" }));
            let hubspot = hubspot(3);
            hubspot.contacts().create(json!({ "email": "ann@acme.com" })).await?;
            hubspot.contacts().find("1", &["email", "firstname"]).await?;
            hubspot.deals().search_by("dealstage", "closedwon", "EQ", &["amount"]).await?;
            hubspot.contacts().associate("1", "companies", "9", "279").await?;
            hubspot.crm("p_pets").delete("5").await?;

            let sent = http.sent();
            assert_eq!(sent[0].url(), "https://api.hubapi.com/crm/v3/objects/contacts");
            assert_eq!(sent[0].header("authorization"), Some("Bearer pat-1"));
            assert_eq!(sent[0].json::<Value>().unwrap(), json!({ "properties": { "email": "ann@acme.com" } }));
            assert_eq!(sent[1].url(), "https://api.hubapi.com/crm/v3/objects/contacts/1?properties=email%2Cfirstname");
            assert_eq!(
                sent[2].json::<Value>().unwrap(),
                json!({
                    "filterGroups": [{ "filters": [{ "propertyName": "dealstage", "operator": "EQ", "value": "closedwon" }] }],
                    "properties": ["amount"],
                })
            );
            assert_eq!(sent[3].method(), "PUT");
            assert_eq!(sent[3].url(), "https://api.hubapi.com/crm/v3/objects/contacts/1/associations/companies/9/279");
            assert_eq!(sent[4].url(), "https://api.hubapi.com/crm/v3/objects/p_pets/5");
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn retries_rate_limits() {
    app()
        .scope(async || {
            let http = client::fake().with(
                "*",
                client::sequence()
                    .push(
                        client::response()
                            .status(429)
                            .json(json!({ "message": "Too many requests" })),
                    )
                    .push(json!({ "results": [] })),
            );
            let page = hubspot(3).companies().all(&[("limit", "10")]).await?;
            assert_eq!(page, json!({ "results": [] }));
            assert_eq!(http.sent().len(), 2);
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn reports_errors() {
    app()
        .scope(async || {
            let _http = client::fake()
                .with(
                    "*/tickets*",
                    client::response()
                        .status(429)
                        .json(json!({ "message": "Too many requests" })),
                )
                .with(
                    "*",
                    client::response()
                        .status(404)
                        .json(json!({ "status": "error", "message": "Object not found" })),
                );
            match hubspot(3).contacts().find("x", &[]).await {
                Err(HubspotError::Api {
                    status, message, ..
                }) => {
                    assert_eq!((status, message.as_str()), (404, "Object not found"));
                }
                other => panic!("{other:?}"),
            }
            match hubspot(1).tickets().all(&[]).await {
                Err(HubspotError::Api { status, .. }) => assert_eq!(status, 429),
                other => panic!("{other:?}"),
            }
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}
