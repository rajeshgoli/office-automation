//! Today's outdoor pollen from the Google Pollen API, for the house app.
//!
//! The Qingping monitors count particles up to PM10, and pollen grains are
//! 15-100 um, so indoor readings say nothing about pollen; this is the
//! forecast for the house's location instead.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use serde_json::Value;

use crate::config::HomePollenConfig;

const FORECAST_URL: &str = "https://pollen.googleapis.com/v1/forecast:lookup";

/// One pollen type (tree, grass, weed) or plant, today.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PollenLevel {
    /// `TREE`, `GRASS`, `WEED`, or a plant code such as `OAK`.
    pub code: String,
    pub name: String,
    /// Universal Pollen Index, 0 (none) to 5 (very high). Absent out of
    /// season.
    pub index: Option<i64>,
    /// The index in words, e.g. `Moderate`.
    pub category: Option<String>,
    pub in_season: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PollenToday {
    /// Local date the forecast is for, `YYYY-MM-DD`.
    pub date: String,
    pub types: Vec<PollenLevel>,
    /// Plants in season with a nonzero index, worst first, at most five.
    pub plants: Vec<PollenLevel>,
    /// Unix seconds this was fetched.
    pub updated_at: f64,
}

impl PollenToday {
    /// The worst type's index, if any type has one.
    pub fn max_index(&self) -> Option<i64> {
        self.types.iter().filter_map(|level| level.index).max()
    }
}

pub async fn fetch_today(config: &HomePollenConfig, now: f64) -> Result<PollenToday> {
    let key = config
        .api_key
        .as_deref()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| anyhow!("no pollen API key"))?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .context("failed to build the pollen HTTP client")?;
    let response = client
        .get(FORECAST_URL)
        // In a header, not the query, so an error message cannot carry it.
        .header("X-Goog-Api-Key", key.trim())
        .query(&[
            ("location.latitude", config.latitude.to_string()),
            ("location.longitude", config.longitude.to_string()),
            ("days", "1".to_string()),
            ("plantsDescription", "false".to_string()),
        ])
        .send()
        .await
        .map_err(|error| anyhow!("pollen request failed: {}", error.without_url()))?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .context("pollen response was not JSON")?;
    if !status.is_success() {
        let message = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("no message");
        return Err(anyhow!("pollen API returned {status}: {message}"));
    }
    parse_forecast(&body, now)
}

pub fn parse_forecast(body: &Value, now: f64) -> Result<PollenToday> {
    let day = body
        .pointer("/dailyInfo/0")
        .ok_or_else(|| anyhow!("pollen forecast has no days"))?;
    let date = match (
        day.pointer("/date/year").and_then(Value::as_i64),
        day.pointer("/date/month").and_then(Value::as_i64),
        day.pointer("/date/day").and_then(Value::as_i64),
    ) {
        (Some(year), Some(month), Some(day)) => format!("{year:04}-{month:02}-{day:02}"),
        _ => return Err(anyhow!("pollen forecast has no date")),
    };
    let levels = |field: &str| -> Vec<PollenLevel> {
        day.get(field)
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_level).collect())
            .unwrap_or_default()
    };
    let types = levels("pollenTypeInfo");
    let mut plants: Vec<PollenLevel> = levels("plantInfo")
        .into_iter()
        .filter(|plant| plant.in_season && plant.index.unwrap_or(0) > 0)
        .collect();
    plants.sort_by_key(|plant| std::cmp::Reverse(plant.index.unwrap_or(0)));
    plants.truncate(5);
    Ok(PollenToday {
        date,
        types,
        plants,
        updated_at: now,
    })
}

fn parse_level(item: &Value) -> Option<PollenLevel> {
    let code = item.get("code")?.as_str()?.to_string();
    let name = item
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or(&code)
        .to_string();
    Some(PollenLevel {
        name,
        index: item.pointer("/indexInfo/value").and_then(Value::as_i64),
        category: item
            .pointer("/indexInfo/category")
            .and_then(Value::as_str)
            .map(str::to_string),
        in_season: item
            .get("inSeason")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        code,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_types_and_the_worst_plants_in_season() {
        let body = json!({
            "regionCode": "US",
            "dailyInfo": [{
                "date": {"year": 2026, "month": 4, "day": 3},
                "pollenTypeInfo": [
                    {"code": "GRASS", "displayName": "Grass", "inSeason": true,
                     "indexInfo": {"value": 2, "category": "Low"}},
                    {"code": "TREE", "displayName": "Tree", "inSeason": true,
                     "indexInfo": {"value": 4, "category": "High"}},
                    {"code": "WEED", "displayName": "Weed"}
                ],
                "plantInfo": [
                    {"code": "OAK", "displayName": "Oak", "inSeason": true,
                     "indexInfo": {"value": 3, "category": "Moderate"}},
                    {"code": "BIRCH", "displayName": "Birch", "inSeason": true,
                     "indexInfo": {"value": 4, "category": "High"}},
                    {"code": "RAGWEED", "displayName": "Ragweed", "inSeason": false},
                    {"code": "PINE", "displayName": "Pine", "inSeason": true,
                     "indexInfo": {"value": 0, "category": "None"}}
                ]
            }]
        });
        let today = parse_forecast(&body, 100.0).unwrap();
        assert_eq!(today.date, "2026-04-03");
        assert_eq!(today.types.len(), 3);
        assert_eq!(today.types[2].index, None);
        assert_eq!(today.max_index(), Some(4));
        let plants: Vec<&str> = today
            .plants
            .iter()
            .map(|plant| plant.name.as_str())
            .collect();
        assert_eq!(plants, ["Birch", "Oak"]);
    }

    #[test]
    fn a_forecast_without_days_is_an_error() {
        assert!(parse_forecast(&json!({"dailyInfo": []}), 0.0).is_err());
    }
}
