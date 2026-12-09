//! meals by day + slot, the week's shopping list, prep days (= python `application/services/meals.py`)

use std::rc::Rc;

use chrono::{Datelike, Duration, NaiveDate};

use super::bus::{ChangeBus, Topic};
use super::errors::{AppError, AppResult};
use std::sync::Arc;

use super::ports::{Clock, FoodCatalog, FoodRepository, KeyValueStore, MealRepository};
use crate::domain::meals::{goal_for, shopping_list, totals, Body, Food, Macros, Meal};

pub fn week_start(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

pub struct MealService {
    pub repo: Rc<dyn MealRepository>,
    pub bus: Rc<ChangeBus>,
    /// shopping ticks: this device only (python keeps them in QSettings)
    pub settings: Rc<dyn KeyValueStore>,
    pub foods: Rc<dyn FoodRepository>,
    /// online lookups ; blocking => worker thread
    pub catalog: Arc<dyn FoodCatalog>,
    pub clock: Rc<dyn Clock>,
}

/// goal keys (synced? no: settings = this device ; same person, set once per device)
const GOAL_KEYS: [&str; 4] = ["meals.goal.kcal", "meals.goal.protein", "meals.goal.carbs", "meals.goal.fat"];

impl MealService {
    pub fn week(&self, start: NaiveDate) -> AppResult<Vec<Meal>> {
        self.repo.between(start, start + Duration::days(6))
    }

    pub fn on(&self, day: NaiveDate) -> AppResult<Vec<Meal>> {
        self.repo.between(day, day)
    }

    pub fn prep_on(&self, day: NaiveDate) -> AppResult<Vec<Meal>> {
        self.repo.prep_between(day, day)
    }

    pub fn shopping(&self, start: NaiveDate) -> AppResult<Vec<(String, usize)>> {
        Ok(shopping_list(&self.week(start)?))
    }

    pub fn meal(&self, id: i64) -> AppResult<Meal> {
        self.repo.get(id)?.ok_or_else(|| AppError::NotFound("That meal is gone.".into()))
    }

    pub fn save(&self, id: Option<i64>, data: &Meal) -> AppResult<i64> {
        let meal = Meal { title: data.title.trim().into(), ingredients: data.ingredients.trim().into(), id,
                          nutrition: data.nutrition.map(|n| n.rounded()), ..data.clone() };
        meal.validate()?;
        if let Some(n) = &meal.nutrition {
            n.validate()?;
        }
        let id = match id {
            None => self.repo.add(&meal)?,
            Some(id) => {
                self.repo.update(&meal)?;
                id
            }
        };
        self.bus.publish(Topic::Meals);
        Ok(id)
    }

    /// plan next week like this one: every meal of `source`'s week again `target - source` days later
    pub fn copy_week(&self, source: NaiveDate, target: NaiveDate) -> AppResult<usize> {
        let shift = target - source;
        let meals = self.week(source)?;
        for m in &meals {
            self.repo.add(&Meal { day: m.day + shift, prep_day: m.prep_day.map(|p| p + shift), id: None, ..m.clone() })?;
        }
        if !meals.is_empty() {
            self.bus.publish(Topic::Meals);
        }
        Ok(meals.len())
    }

    pub fn bought(&self, start: NaiveDate) -> Vec<String> {
        self.settings.get(&format!("meals.bought.{start}")).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from).collect()
    }

    pub fn set_bought(&self, start: NaiveDate, items: &[String]) -> AppResult {
        self.settings.set(&format!("meals.bought.{start}"), Some(&items.join("\n")))
    }

    pub fn delete(&self, id: i64) -> AppResult {
        self.repo.delete(id)?;
        self.bus.publish(Topic::Meals);
        Ok(())
    }

    // ---- nutrition ----

    /// what was eaten on `day`
    pub fn eaten(&self, day: NaiveDate) -> AppResult<Macros> {
        Ok(totals(&self.on(day)?))
    }

    /// none until the user sets one
    pub fn goal(&self) -> Option<Macros> {
        let v: Vec<f64> = GOAL_KEYS.iter().map(|k| self.settings.get(k).and_then(|s| s.parse().ok()).unwrap_or(0.0)).collect();
        (v[0] > 0.0).then(|| Macros { kcal: v[0], protein: v[1], carbs: v[2], fat: v[3] })
    }

    pub fn set_goal(&self, goal: Option<Macros>) -> AppResult {
        if let Some(g) = &goal {
            g.validate()?;
        }
        let vals = goal.map(|g| [g.kcal, g.protein, g.carbs, g.fat]);
        for (i, k) in GOAL_KEYS.iter().enumerate() {
            let v = vals.map(|v| format!("{}", v[i].round()));
            self.settings.set(k, v.as_deref())?;
        }
        self.bus.publish(Topic::Meals);
        Ok(())
    }

    /// goal from kcal alone (protein 1.4 g per 1000 kcal x 50 ~ 20 %)
    pub fn goal_from_kcal(kcal: f64) -> Macros {
        goal_for(kcal, kcal * 0.20 / 4.0)
    }

    pub fn goal_from_body(&self, body: &Body) -> AppResult<Macros> {
        body.validate()?;
        Ok(body.goal())
    }

    pub fn foods_matching(&self, text: &str) -> AppResult<Vec<Food>> {
        if text.trim().is_empty() {
            return self.foods.recent(30);
        }
        self.foods.search(text, 30)
    }

    /// keeps a food for next time (typed | found online) ; returns its id
    pub fn keep_food(&self, food: &Food) -> AppResult<i64> {
        food.validate()?;
        let existing = if food.id.is_none() { self.foods.by_barcode(&food.barcode)? } else { None };
        let food = Food { id: food.id.or(existing.and_then(|f| f.id)), name: food.name.trim().into(), ..food.clone() };
        self.foods.save(&food, &self.clock.now().format("%Y-%m-%dT%H:%M:%S").to_string())
    }

    pub fn set_favourite(&self, food: &Food, on: bool) -> AppResult {
        self.foods.save(&Food { favourite: on, ..food.clone() }, "").map(|_| ())
    }

    pub fn forget_food(&self, id: i64) -> AppResult {
        self.foods.delete(id)
    }
}
