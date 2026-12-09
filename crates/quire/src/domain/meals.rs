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
    /// what the meal gives (rust 0.58+, synced as extra keys ; none = not counted)
    pub nutrition: Option<Macros>,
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

// ---- nutrition (calorie tracker, rust only 2026-12-09) ----------------------------------------------------------

/// energy + macronutrients ; per 100 g in a `Food`, absolute in a `Meal`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Macros {
    pub kcal: f64,
    pub protein: f64,
    pub carbs: f64,
    pub fat: f64,
}

impl Macros {
    /// per-100 g values -> `grams` eaten
    pub fn for_grams(&self, grams: f64) -> Macros {
        let k = grams / 100.0;
        Macros { kcal: self.kcal * k, protein: self.protein * k, carbs: self.carbs * k, fat: self.fat * k }
    }

    pub fn plus(&self, o: &Macros) -> Macros {
        Macros { kcal: self.kcal + o.kcal, protein: self.protein + o.protein, carbs: self.carbs + o.carbs, fat: self.fat + o.fat }
    }

    /// whole numbers, as shown + stored
    pub fn rounded(&self) -> Macros {
        let r = |v: f64| (v * 10.0).round() / 10.0;
        Macros { kcal: self.kcal.round(), protein: r(self.protein), carbs: r(self.carbs), fat: r(self.fat) }
    }

    pub fn validate(&self) -> Checked {
        let all = [self.kcal, self.protein, self.carbs, self.fat];
        if all.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 20_000.0) {
            return Err(ValidationError("Calories and nutrients must be numbers of zero or more."));
        }
        Ok(())
    }
}

/// what was eaten in these meals (meals without nutrition count as zero)
pub fn totals(meals: &[Meal]) -> Macros {
    meals.iter().filter_map(|m| m.nutrition).fold(Macros::default(), |a, b| a.plus(&b))
}

/// a food from the catalogue or typed in by hand ; values per 100 g
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Food {
    pub id: Option<i64>,
    pub name: String,
    pub brand: String,
    pub barcode: String,
    pub per_100g: Macros,
    /// one usual portion, when known (a pot of yoghurt, a slice)
    pub serving_g: Option<f64>,
    pub favourite: bool,
}

impl Food {
    pub fn validate(&self) -> Checked {
        if self.name.trim().is_empty() {
            return Err(ValidationError("Give the food a name."));
        }
        self.per_100g.validate()
    }

    /// "Greek yoghurt · Fage"
    pub fn label(&self) -> String {
        if self.brand.trim().is_empty() { self.name.clone() } else { format!("{} · {}", self.name, self.brand) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sex {
    Female,
    Male,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Lose,
    Keep,
    Gain,
}

/// body + habits -> daily goal ; mifflin-st jeor bmr x activity (1.2 .. 1.9) ; lose/gain = -/+ 400 kcal
pub struct Body {
    pub weight_kg: f64,
    pub height_cm: f64,
    pub age: u32,
    pub sex: Sex,
    pub activity: f64,
    pub aim: Aim,
}

impl Body {
    pub fn validate(&self) -> Checked {
        if !(25.0..=350.0).contains(&self.weight_kg) || !(100.0..=250.0).contains(&self.height_cm) || !(12..=110).contains(&self.age) {
            return Err(ValidationError("Check weight, height and age."));
        }
        if !(1.1..=2.0).contains(&self.activity) {
            return Err(ValidationError("Pick how active you are."));
        }
        Ok(())
    }

    pub fn daily_kcal(&self) -> f64 {
        let base = 10.0 * self.weight_kg + 6.25 * self.height_cm - 5.0 * f64::from(self.age);
        let bmr = base + if self.sex == Sex::Male { 5.0 } else { -161.0 };
        let adjust = match self.aim {
            Aim::Lose => -400.0,
            Aim::Keep => 0.0,
            Aim::Gain => 300.0,
        };
        // never below 1200 kcal <- unsafe without a doctor
        (bmr * self.activity + adjust).max(1200.0).round()
    }

    /// goal: protein 1.6 g/kg (lose) | 1.2 g/kg, fat 30 % of kcal, carbs = rest
    pub fn goal(&self) -> Macros {
        goal_for(self.daily_kcal(), self.weight_kg * if self.aim == Aim::Lose { 1.6 } else { 1.2 })
    }
}

/// kcal + protein grams -> full goal ; fat 30 %, carbs fill the rest (>= 0)
pub fn goal_for(kcal: f64, protein: f64) -> Macros {
    let fat = (kcal * 0.30 / 9.0).round();
    let carbs = ((kcal - protein * 4.0 - fat * 9.0) / 4.0).max(0.0).round();
    Macros { kcal, protein: protein.round(), carbs, fat }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shopping_list_matches_python() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let m = |day: NaiveDate, slot: &str, ing: &str| Meal { day, slot: slot.into(), title: "x".into(), ingredients: ing.into(), prep_day: None, nutrition: None, id: None };
        let meals = [m(d, "dinner", "- Pasta\n- tomatoes\n"), m(d, "lunch", "Tomatoes\nfeta"), m(d.succ_opt().unwrap(), "breakfast", "eggs")];
        assert_eq!(shopping_list(&meals), vec![("Tomatoes".to_string(), 2), ("feta".into(), 1), ("Pasta".into(), 1), ("eggs".into(), 1)]);
    }

    #[test]
    fn grams_scale_per_100g() {
        let per = Macros { kcal: 120.0, protein: 10.0, carbs: 4.0, fat: 7.0 };
        assert_eq!(per.for_grams(150.0), Macros { kcal: 180.0, protein: 15.0, carbs: 6.0, fat: 10.5 });
    }

    #[test]
    fn mifflin_st_jeor() {
        let b = Body { weight_kg: 60.0, height_cm: 165.0, age: 25, sex: Sex::Female, activity: 1.375, aim: Aim::Keep };
        // 600 + 1031.25 - 125 - 161 = 1345.25 ; x1.375 = 1849.7
        assert_eq!(b.daily_kcal(), 1850.0);
        let g = b.goal();
        assert_eq!((g.protein, g.fat), (72.0, 62.0));
        assert!(Body { aim: Aim::Lose, weight_kg: 40.0, ..b }.daily_kcal() >= 1200.0);
    }

    #[test]
    fn totals_skip_meals_without_nutrition() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let n = Some(Macros { kcal: 500.0, protein: 20.0, carbs: 60.0, fat: 15.0 });
        let m = |nutrition| Meal { day: d, slot: "lunch".into(), title: "x".into(), ingredients: String::new(), prep_day: None, nutrition, id: None };
        assert_eq!(totals(&[m(n), m(None), m(n)]).kcal, 1000.0);
    }
}
