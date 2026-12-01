//! meal plan, prep, shopping list (= python `domain/meals.py`; synced kind `meal`)

use chrono::NaiveDate;

use super::errors::{Checked, ValidationError};

pub const SLOTS: [&str; 4] = ["breakfast", "lunch", "dinner", "snack"];

#[derive(Clone, Debug, PartialEq)]
pub struct Meal {
    pub day: NaiveDate,
    pub slot: String,
    pub title: String,
    /// one per line ("- " allowed), for the shopping list
    pub ingredients: String,
    /// cooked ahead on this day
    pub prep_day: Option<NaiveDate>,
    pub id: Option<i64>,
}

impl Meal {
    pub fn validate(&self) -> Checked {
        if self.title.trim().is_empty() {
            return Err(ValidationError("Give the meal a name."));
        }
        if !SLOTS.contains(&self.slot.as_str()) {
            return Err(ValidationError("Pick breakfast, lunch, dinner or a snack."));
        }
        if self.prep_day.is_some_and(|p| p > self.day) {
            return Err(ValidationError("Prep it before the day you eat it."));
        }
        Ok(())
    }
}

pub fn slot_index(slot: &str) -> usize {
    SLOTS.iter().position(|s| *s == slot).unwrap_or(9)
}

pub fn ingredient_lines(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// every ingredient once (case ignored, first spelling kept) + how many meals need it; day then slot order
pub fn shopping_list(meals: &[Meal]) -> Vec<(String, usize)> {
    let mut order: Vec<&Meal> = meals.iter().collect();
    order.sort_by_key(|m| (m.day, slot_index(&m.slot)));
    let mut out: Vec<(String, String, usize)> = Vec::new(); // key, shown, count
    for m in order {
        for item in ingredient_lines(&m.ingredients) {
            let key = item.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
            match out.iter_mut().find(|x| x.0 == key) {
                Some(x) => x.2 += 1,
                None => out.push((key, item, 1)),
            }
        }
    }
    out.into_iter().map(|(_, shown, n)| (shown, n)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shopping_list_matches_python() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let m = |day: NaiveDate, slot: &str, ing: &str| Meal { day, slot: slot.into(), title: "x".into(), ingredients: ing.into(), prep_day: None, id: None };
        let meals = [m(d, "dinner", "- Pasta\n- tomatoes\n"), m(d, "lunch", "Tomatoes\nfeta"), m(d.succ_opt().unwrap(), "breakfast", "eggs")];
        assert_eq!(shopping_list(&meals), vec![("Tomatoes".to_string(), 2), ("feta".into(), 1), ("Pasta".into(), 1), ("eggs".into(), 1)]);
    }
}
