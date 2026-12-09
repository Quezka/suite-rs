//! open food facts (free, open data, no key) -> `Food` per 100 g
//! ! generic user agent only (no user data) ; blocking => worker thread

use std::sync::Arc;

use serde_json::Value;

use super::http::{urlencode, Http};
use crate::application::ports::FoodCatalog;
use crate::domain::meals::{Food, Macros};

const FIELDS: &str = "code,product_name,product_name_it,product_name_en,brands,nutriments,serving_quantity";

pub struct OpenFoodFacts {
    http: Arc<dyn Http>,
    base: String,
}

impl OpenFoodFacts {
    pub fn new(http: Arc<dyn Http>) -> Self {
        Self { http, base: "https://world.openfoodfacts.org".into() }
    }

    fn get(&self, url: &str) -> Result<Value, String> {
        let headers = [("User-Agent", format!("Quire/{} (desktop)", env!("CARGO_PKG_VERSION"))), ("Accept", "application/json".to_string())];
        let (status, body) = self.http.send("GET", url, &headers, None)?;
        if status == 404 {
            return Ok(Value::Null);
        }
        if !(200..300).contains(&status) {
            return Err(format!("The food catalogue answered {status}."));
        }
        serde_json::from_str(&body).map_err(|e| e.to_string())
    }
}

fn num(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

/// one product json -> food ; none without a name or energy
pub fn parse_product(p: &Value) -> Option<Food> {
    let text = |k: &str| p.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let name = text("product_name_it").or_else(|| text("product_name")).or_else(|| text("product_name_en"))?;
    let n = p.get("nutriments")?;
    let kcal = num(n, "energy-kcal_100g").or_else(|| num(n, "energy_100g").map(|kj| kj / 4.184))?;
    let brand = text("brands").map(|b| b.split(',').next().unwrap_or("").trim().to_string()).unwrap_or_default();
    Some(Food {
        id: None,
        name,
        brand,
        barcode: text("code").unwrap_or_default(),
        per_100g: Macros {
            kcal: kcal.round(),
            protein: num(n, "proteins_100g").unwrap_or(0.0),
            carbs: num(n, "carbohydrates_100g").unwrap_or(0.0),
            fat: num(n, "fat_100g").unwrap_or(0.0),
        }
        .rounded(),
        serving_g: num(p, "serving_quantity").filter(|g| *g > 0.0 && *g < 2000.0),
        favourite: false,
    })
}

impl FoodCatalog for OpenFoodFacts {
    fn search(&self, text: &str) -> Result<Vec<Food>, String> {
        let url = format!("{}/cgi/search.pl?search_terms={}&search_simple=1&action=process&json=1&page_size=24&fields={FIELDS}",
                          self.base, urlencode(text.trim()));
        let v = self.get(&url)?;
        Ok(v.get("products").and_then(Value::as_array).map(|a| a.iter().filter_map(parse_product).collect()).unwrap_or_default())
    }

    fn barcode(&self, code: &str) -> Result<Option<Food>, String> {
        let digits: String = code.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 6 {
            return Ok(None);
        }
        let v = self.get(&format!("{}/api/v2/product/{digits}?fields={FIELDS}", self.base))?;
        Ok(v.get("product").and_then(parse_product))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn product_from_kj_and_strings() {
        let p = json!({"code": "8001", "product_name": "Yogurt greco", "brands": "Fage, Total",
            "nutriments": {"energy_100g": 418.4, "proteins_100g": "10,3", "carbohydrates_100g": 4, "fat_100g": 5}, "serving_quantity": 170});
        let f = parse_product(&p).unwrap();
        assert_eq!((f.name.as_str(), f.brand.as_str(), f.per_100g.kcal, f.per_100g.protein, f.serving_g), ("Yogurt greco", "Fage", 100.0, 10.3, Some(170.0)));
        assert!(parse_product(&json!({"product_name": "x", "nutriments": {}})).is_none());
    }
}
