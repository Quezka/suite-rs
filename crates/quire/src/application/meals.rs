//! meals by day + slot, the week's shopping list, prep days (= python `application/services/meals.py`)

use std::rc::Rc;

use chrono::{Datelike, Duration, NaiveDate};

use super::bus::{ChangeBus, Topic};
use super::errors::{AppError, AppResult};
use super::ports::{KeyValueStore, MealRepository};
use crate::domain::meals::{shopping_list, Meal};

pub fn week_start(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

pub struct MealService {
    pub repo: Rc<dyn MealRepository>,
    pub bus: Rc<ChangeBus>,
    /// shopping ticks: this device only (python keeps them in QSettings)
    pub settings: Rc<dyn KeyValueStore>,
}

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
        let meal = Meal { title: data.title.trim().into(), ingredients: data.ingredients.trim().into(), id, ..data.clone() };
        meal.validate()?;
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
}
