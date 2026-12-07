![Laravel Rust HubSpot](banners/laravel-rust-hubspot.png)

# Laravel Rust HubSpot

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-hubspot?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-hubspot/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-hubspot/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-hubspot/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-hubspot?style=flat-square)](LICENSE.md)

[HubSpot](https://www.hubspot.com/) API client for [Laravel for Rust](https://laravel.com/rust): CRM objects (contacts, companies, deals, tickets and custom objects) with search and associations, form submissions and marketing emails. Rate-limited calls (429) are retried.

Rust port of [jeffersongoncalves/laravel-hubspot](https://github.com/jeffersongoncalves/laravel-hubspot). Same `crm(type)` resource and retry settings; failures are `Err` with HubSpot's status and message.

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

## Installation

```toml
[dependencies]
laravel-rust-hubspot = { git = "https://github.com/jeffersongoncalves/laravel-rust-hubspot" }
```

```rust
providers.add(laravel_rust_hubspot::HubspotServiceProvider);
```

| Env | Default | |
|---|---|---|
| `HUBSPOT_TOKEN` | empty | Private app access token |
| `HUBSPOT_RETRY_TIMES` | `3` | Retries on 429 (0 disables) |
| `HUBSPOT_RETRY_DELAY` | `1000` | Milliseconds; `Retry-After` wins |
| `HUBSPOT_BASE_URL` | `https://api.hubapi.com` | |

## Usage

```rust
use laravel::container::Inject;
use laravel_rust_hubspot::Hubspot;
use serde_json::json;

async fn crm(hubspot: Inject<Hubspot>) -> laravel::Result<()> {
    let contact = hubspot.contacts().create(json!({ "email": "ann@example.com", "firstname": "Ann" })).await?;
    let id = contact["id"].as_str().unwrap_or_default();
    hubspot.contacts().associate(id, "companies", "9876", "contact_to_company").await?;

    let won = hubspot.deals().search_by("dealstage", "closedwon", "EQ", &["dealname", "amount"]).await?;
    let pets = hubspot.crm("p_pets").all(&[("limit", "50")]).await?;
    Ok(())
}
```

| Call | |
|---|---|
| `contacts()`, `companies()`, `deals()`, `tickets()`, `crm(type)` | → `CrmObject` |
| `.all(query)`, `.find(id, properties)`, `.create(props)`, `.update(id, props)`, `.delete(id)` | |
| `.search(payload)`, `.search_by(property, value, operator, properties)` | |
| `.associate(id, to_type, to_id, association_type)`, `.associations(id, to_type, query)` | |
| `form_submissions(form_guid, query)`, `marketing_emails(query)` | |

Every call returns the API's JSON as `serde_json::Value`; `get/post/patch/put/delete` reach any other endpoint.

## Errors

`Result<_, HubspotError>`: `Api { status, message, body }` (also a 429 that outlived the retries), `Http(..)`.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
