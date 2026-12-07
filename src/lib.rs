//! HubSpot API client for Laravel for Rust: CRM objects (contacts, companies, deals, tickets and
//! custom objects) with search and associations, form submissions and marketing emails. Rate
//! limited calls (429) are retried.

use std::fmt;
use std::time::Duration;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::client::{self, PendingRequest, Response};
use serde_json::{Value, json};

/// Package config, read from `HUBSPOT_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubspotConfig {
    /// Private app access token, `HUBSPOT_TOKEN`.
    pub token: String,
    /// `HUBSPOT_BASE_URL`, default `https://api.hubapi.com`.
    pub base_url: String,
    /// Retries on 429, `HUBSPOT_RETRY_TIMES`, default 3.
    pub retry_times: u32,
    /// Delay between retries, `HUBSPOT_RETRY_DELAY` (ms), default 1000. A `Retry-After` header
    /// wins.
    pub retry_delay: Duration,
}

impl Default for HubspotConfig {
    fn default() -> Self {
        Self {
            token: String::new(),
            base_url: "https://api.hubapi.com".into(),
            retry_times: 3,
            retry_delay: Duration::from_secs(1),
        }
    }
}

/// A failed call.
#[derive(Debug)]
pub enum HubspotError {
    /// HubSpot refused the call: its `message` (or `error_description` / `error`), the HTTP
    /// status and the whole body.
    Api {
        status: u16,
        message: String,
        body: Value,
    },
    Http(client::Error),
}

impl fmt::Display for HubspotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api { message, .. } => f.write_str(message),
            Self::Http(error) => write!(f, "HubSpot request failed: {error}"),
        }
    }
}

impl std::error::Error for HubspotError {}

pub type Result<T> = std::result::Result<T, HubspotError>;

fn api_error(response: &Response) -> HubspotError {
    let status = response.status().as_u16();
    let body: Value = response.json().unwrap_or(Value::Null);
    let message = body["message"]
        .as_str()
        .or_else(|| body["error_description"].as_str())
        .or_else(|| body["error"].as_str())
        .map_or_else(
            || format!("HubSpot API error (HTTP {status})."),
            str::to_owned,
        );
    HubspotError::Api {
        status,
        message,
        body,
    }
}

/// HubSpot API client.
#[derive(Debug, Clone, Default)]
pub struct Hubspot {
    config: HubspotConfig,
}

#[allow(clippy::missing_errors_doc)]
impl Hubspot {
    #[must_use]
    pub fn new(config: HubspotConfig) -> Self {
        Self { config }
    }

    async fn send(&self, request: impl FnOnce(PendingRequest) -> PendingRequest) -> Result<Value> {
        let mut pending = PendingRequest::new()
            .base_url(self.config.base_url.trim_end_matches('/'))
            .token(&self.config.token)
            .accept_json();
        if self.config.retry_times > 0 {
            pending = pending
                .retry(self.config.retry_times, self.config.retry_delay)
                .retry_when(|error, _| {
                    matches!(error, client::Error::Status(response) if response.status().as_u16() == 429)
                });
        }
        let response = match request(pending).send().await {
            Ok(response) => response,
            // Retries exhausted: the last 429 comes back as an error.
            Err(client::Error::Status(response)) => return Err(api_error(&response)),
            Err(error) => return Err(HubspotError::Http(error)),
        };
        if response.failed() {
            return Err(api_error(&response));
        }
        Ok(response.json().unwrap_or(Value::Null))
    }

    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let query = query.to_vec();
        self.send(|r| r.get(path).query(query)).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.send(|r| r.post(path).json(body)).await
    }

    pub async fn patch(&self, path: &str, body: Value) -> Result<Value> {
        self.send(|r| r.patch(path).json(body)).await
    }

    pub async fn put(&self, path: &str, body: Value) -> Result<Value> {
        self.send(|r| r.put(path).json(body)).await
    }

    pub async fn delete(&self, path: &str) -> Result<Value> {
        self.send(|r| r.delete(path)).await
    }

    /// Any CRM object type: `contacts`, `companies`, `deals`, `tickets`, `p_my_object`, ...
    #[must_use]
    pub const fn crm<'a>(&'a self, object_type: &'a str) -> CrmObject<'a> {
        CrmObject {
            client: self,
            kind: object_type,
        }
    }

    #[must_use]
    pub const fn contacts(&self) -> CrmObject<'_> {
        self.crm("contacts")
    }

    #[must_use]
    pub const fn companies(&self) -> CrmObject<'_> {
        self.crm("companies")
    }

    #[must_use]
    pub const fn deals(&self) -> CrmObject<'_> {
        self.crm("deals")
    }

    #[must_use]
    pub const fn tickets(&self) -> CrmObject<'_> {
        self.crm("tickets")
    }

    pub async fn form_submissions(&self, form_guid: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.get(
            &format!("/form-integrations/v1/submissions/forms/{form_guid}"),
            query,
        )
        .await
    }

    pub async fn marketing_emails(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.get("/marketing/v3/emails", query).await
    }
}

/// Records of one CRM object type (`/crm/v3/objects/<type>`).
pub struct CrmObject<'a> {
    client: &'a Hubspot,
    kind: &'a str,
}

#[allow(clippy::missing_errors_doc)]
impl CrmObject<'_> {
    fn path(&self, suffix: &str) -> String {
        format!("/crm/v3/objects/{}{suffix}", self.kind)
    }

    /// A page of records (`limit`, `after`, `properties`, `associations`, ...).
    pub async fn all(&self, query: &[(&str, &str)]) -> Result<Value> {
        self.client.get(&self.path(""), query).await
    }

    /// A record, optionally with only some `properties`.
    pub async fn find(&self, id: &str, properties: &[&str]) -> Result<Value> {
        let properties = properties.join(",");
        let query: &[(&str, &str)] = if properties.is_empty() {
            &[]
        } else {
            &[("properties", &properties)]
        };
        self.client.get(&self.path(&format!("/{id}")), query).await
    }

    pub async fn create(&self, properties: Value) -> Result<Value> {
        self.client
            .post(&self.path(""), json!({ "properties": properties }))
            .await
    }

    pub async fn update(&self, id: &str, properties: Value) -> Result<Value> {
        self.client
            .patch(
                &self.path(&format!("/{id}")),
                json!({ "properties": properties }),
            )
            .await
    }

    /// Archives the record.
    pub async fn delete(&self, id: &str) -> Result<()> {
        self.client
            .delete(&self.path(&format!("/{id}")))
            .await
            .map(drop)
    }

    /// A raw search body (`filterGroups`, `sorts`, `properties`, `limit`, `after`).
    pub async fn search(&self, payload: Value) -> Result<Value> {
        self.client.post(&self.path("/search"), payload).await
    }

    /// One filter: `property <operator> value` (`EQ`, `NEQ`, `GT`, `CONTAINS_TOKEN`, ...).
    pub async fn search_by(
        &self,
        property: &str,
        value: &str,
        operator: &str,
        properties: &[&str],
    ) -> Result<Value> {
        let mut payload = json!({
            "filterGroups": [{ "filters": [{ "propertyName": property, "operator": operator, "value": value }] }],
        });
        if !properties.is_empty() {
            payload["properties"] = json!(properties);
        }
        self.search(payload).await
    }

    /// Associates the record with another (`association_type`: id or label, as v3 takes it).
    pub async fn associate(
        &self,
        id: &str,
        to_object_type: &str,
        to_id: &str,
        association_type: &str,
    ) -> Result<Value> {
        self.client
            .put(
                &self.path(&format!(
                    "/{id}/associations/{to_object_type}/{to_id}/{association_type}"
                )),
                json!({}),
            )
            .await
    }

    pub async fn associations(
        &self,
        id: &str,
        to_object_type: &str,
        query: &[(&str, &str)],
    ) -> Result<Value> {
        self.client
            .get(
                &self.path(&format!("/{id}/associations/{to_object_type}")),
                query,
            )
            .await
    }
}

/// Reads `HUBSPOT_*` and registers a shared [`Hubspot`] (`Inject<Hubspot>`).
pub struct HubspotServiceProvider;

impl ServiceProvider for HubspotServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = HubspotConfig::default();
        config.set(HubspotConfig {
            token: env.get("HUBSPOT_TOKEN").unwrap_or_default(),
            base_url: env
                .get::<String>("HUBSPOT_BASE_URL")
                .filter(|v| !v.is_empty())
                .unwrap_or(defaults.base_url),
            retry_times: env
                .get("HUBSPOT_RETRY_TIMES")
                .unwrap_or(defaults.retry_times),
            retry_delay: env
                .get::<u64>("HUBSPOT_RETRY_DELAY")
                .map_or(defaults.retry_delay, Duration::from_millis),
        });
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<HubspotConfig>().clone();
        app.instance(Hubspot::new(config));
    }
}
