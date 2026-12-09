//! meal nutrition + foods (rust only): stored, synced as extra keys, goal, food catalogue kept per device

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use chrono::{NaiveDate, NaiveDateTime};
use quire::application::bus::ChangeBus;
use quire::application::meals::MealService;
use quire::application::ports::{Clock, FoodCatalog};
use quire::domain::meals::{Food, Macros, Meal};
use quire::infrastructure::repositories::{SqliteFoods, SqliteMeals, SqliteSettings};
use quire::infrastructure::sqlite::Database;
use quire::infrastructure::sync_store::SyncStore;

struct Fixed(Cell<NaiveDateTime>);
impl Clock for Fixed {
    fn now(&self) -> NaiveDateTime {
        self.0.get()
    }
}

struct Offline;
impl FoodCatalog for Offline {
    fn search(&self, _: &str) -> Result<Vec<Food>, String> {
        Err("offline".into())
    }
    fn barcode(&self, _: &str) -> Result<Option<Food>, String> {
        Ok(None)
    }
}

fn day(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn setup() -> (MealService, Rc<Database>) {
    let db = Rc::new(Database::in_memory().unwrap());
    let clock = Rc::new(Fixed(Cell::new(day("2026-12-09").and_hms_opt(12, 0, 0).unwrap())));
    let s = MealService {
        repo: Rc::new(SqliteMeals(db.clone())),
        bus: Rc::new(ChangeBus::default()),
        settings: Rc::new(SqliteSettings(db.clone())),
        foods: Rc::new(SqliteFoods(db.clone())),
        catalog: Arc::new(Offline),
        clock,
    };
    (s, db)
}

fn meal(title: &str, nutrition: Option<Macros>) -> Meal {
    Meal { day: day("2026-12-09"), slot: "lunch".into(), title: title.into(), ingredients: String::new(), prep_day: None, nutrition, id: None }
}

#[test]
fn nutrition_is_stored_and_totalled() {
    let (s, _) = setup();
    let n = Macros { kcal: 512.4, protein: 21.26, carbs: 60.0, fat: 14.0 };
    let id = s.save(None, &meal("Pasta", Some(n))).unwrap();
    s.save(None, &meal("Apple", None)).unwrap();
    assert_eq!(s.meal(id).unwrap().nutrition, Some(Macros { kcal: 512.0, protein: 21.3, carbs: 60.0, fat: 14.0 }));
    assert_eq!(s.eaten(day("2026-12-09")).unwrap().kcal, 512.0);
    assert!(s.save(None, &meal("Bad", Some(Macros { kcal: -1.0, ..n }))).is_err());
}

#[test]
fn sync_carries_nutrition_only_when_counted() {
    let (s, db) = setup();
    s.save(None, &meal("Pasta", Some(Macros { kcal: 500.0, protein: 20.0, carbs: 60.0, fat: 14.0 }))).unwrap();
    s.save(None, &meal("Apple", None)).unwrap();
    let out = SyncStore::new(&db.conn).outgoing().unwrap();
    let data: Vec<serde_json::Value> = out.iter().filter(|r| r.kind == "meal").map(|r| r.data.clone().unwrap()).collect();
    let pasta = data.iter().find(|d| d["title"] == "Pasta").unwrap();
    let apple = data.iter().find(|d| d["title"] == "Apple").unwrap();
    assert_eq!(pasta["kcal"], 500.0);
    assert_eq!(pasta["protein"], 20.0);
    assert!(apple.get("kcal").is_none());
    // the record comes back on another device the same
    let other = Database::in_memory().unwrap();
    SyncStore::new(&other.conn).apply(&out).unwrap();
    let kcal: f64 = other.conn.query_row("SELECT kcal FROM meals WHERE title = 'Pasta'", [], |r| r.get(0)).unwrap();
    assert_eq!(kcal, 500.0);
}

#[test]
fn goal_is_kept_and_removed() {
    let (s, _) = setup();
    assert!(s.goal().is_none());
    s.set_goal(Some(MealService::goal_from_kcal(2000.0))).unwrap();
    let g = s.goal().unwrap();
    assert_eq!((g.kcal, g.protein, g.fat), (2000.0, 100.0, 67.0));
    s.set_goal(None).unwrap();
    assert!(s.goal().is_none());
}

#[test]
fn foods_are_kept_once_per_barcode_and_found_again() {
    let (s, _) = setup();
    let yoghurt = Food { name: "Greek yoghurt".into(), brand: "Fage".into(), barcode: "5201054017463".into(),
                         per_100g: Macros { kcal: 97.0, protein: 9.0, carbs: 4.0, fat: 5.0 }, ..Food::default() };
    let a = s.keep_food(&yoghurt).unwrap();
    let b = s.keep_food(&yoghurt).unwrap();
    assert_eq!(a, b);
    assert_eq!(s.foods_matching("greek").unwrap().len(), 1);
    assert_eq!(s.foods_matching("").unwrap().len(), 1);
    assert_eq!(s.foods_matching("5201054017463").unwrap()[0].name, "Greek yoghurt");
}
