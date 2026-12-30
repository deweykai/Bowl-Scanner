//! Looks bowls up in the Odoo inventory. Only ever reads from it.

use std::time::Duration;

use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    bowls::Details,
    error::{AppError, Result},
};

const TIMEOUT: Duration = Duration::from_secs(15);
const CATEGORY: &str = "Bowls";

pub struct Inventory {
    http: reqwest::Client,
    base_url: String,
}

/// A bowl found in the inventory.
pub struct Found {
    pub id: i64,
    pub details: Details,
}

#[derive(Deserialize)]
struct Product {
    id: i64,
    #[serde(default)]
    product_properties: Vec<Property>,
}

/// A property defined on the product category. `name` is a random id in Odoo,
/// so properties are recognised by `string`, their visible label.
#[derive(Deserialize)]
struct Property {
    string: String,
    #[serde(default, deserialize_with = "text")]
    value: String,
}

#[derive(Deserialize)]
struct Stock {
    /// Id and display name.
    location_id: (i64, String),
}

/// Odoo uses `false` for blank text.
fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s.trim().to_owned(),
        _ => String::new(),
    })
}

impl Inventory {
    pub fn new(base_url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                // Never carry a user's key to another address.
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            base_url: base_url.trim_end_matches('/').to_owned(),
        })
    }

    /// Fails unless the key can read bowls.
    pub async fn check_key(&self, key: &str) -> Result<()> {
        let domain = json!([["categ_id.complete_name", "=", CATEGORY]]);
        let bowls: Vec<Product> = self
            .search(
                key,
                "product.product",
                domain,
                json!(["product_properties"]),
                1,
            )
            .await?;
        if bowls.is_empty() {
            return Err(AppError::bad(
                "This key can't see any bowls in the inventory.",
            ));
        }
        Ok(())
    }

    /// Finds the bowl whose internal reference is `serial`, if there is one.
    pub async fn find(&self, key: &str, serial: &str) -> Result<Option<Found>> {
        let domain = json!([
            ["default_code", "=", serial],
            ["categ_id.complete_name", "=", CATEGORY]
        ]);
        let mut products: Vec<Product> = self
            .search(
                key,
                "product.product",
                domain,
                json!(["product_properties"]),
                2,
            )
            .await?;
        if products.len() > 1 {
            return Err(AppError::Conflict(format!(
                "More than one bowl in the inventory has serial number {serial}."
            )));
        }
        let Some(product) = products.pop() else {
            return Ok(None);
        };

        let domain = json!([
            ["product_id", "=", product.id],
            ["location_id.usage", "=", "internal"],
            ["quantity", ">", 0]
        ]);
        let stock: Vec<Stock> = self
            .search(key, "stock.quant", domain, json!(["location_id"]), 10)
            .await?;
        let mut locations: Vec<String> = stock.into_iter().map(|s| s.location_id.1).collect();
        locations.sort();
        locations.dedup();

        let property = |label: &str| {
            product
                .product_properties
                .iter()
                .find(|p| p.string.trim().eq_ignore_ascii_case(label))
                .map(|p| p.value.clone())
                .unwrap_or_default()
        };
        let details = Details {
            serial: serial.to_owned(),
            size: property("Size"),
            note: property("Note"),
            alchemy: property("Alchemy"),
            previous_location: locations.join(", "),
        };
        Ok(Some(Found {
            id: product.id,
            details,
        }))
    }

    /// The product's page in Odoo, for people who can log in there.
    pub fn product_url(&self, id: i64) -> String {
        format!("{}/odoo/product.product/{id}", self.base_url)
    }

    async fn search<T: DeserializeOwned>(
        &self,
        key: &str,
        model: &str,
        domain: Value,
        fields: Value,
        limit: u32,
    ) -> Result<Vec<T>> {
        let response = self
            .http
            .post(format!("{}/json/2/{model}/search_read", self.base_url))
            .bearer_auth(key)
            .json(&json!({ "domain": domain, "fields": fields, "limit": limit }))
            .send()
            .await
            .map_err(|e| {
                tracing::warn!("inventory request failed: {e:?}");
                AppError::Upstream("Couldn't reach the inventory. Try again.".into())
            })?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => {
                return Err(AppError::bad("The inventory didn't accept this key."));
            }
            StatusCode::FORBIDDEN => {
                return Err(AppError::bad(
                    "This key isn't allowed to read bowls and their locations.",
                ));
            }
            status => {
                tracing::warn!("inventory returned {status} for {model}");
                return Err(AppError::Upstream(
                    "The inventory returned an error. Try again.".into(),
                ));
            }
        }
        response.json().await.map_err(|e| {
            tracing::warn!("unexpected inventory response for {model}: {e:?}");
            AppError::Upstream("The inventory sent an unexpected reply.".into())
        })
    }
}
