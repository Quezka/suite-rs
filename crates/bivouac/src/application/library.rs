//! the pack shelf: import, create, pick, edit, delete ; school branding (= python `application/library.py`)

use std::path::Path;

use super::errors::{AppError, AppResult};
use super::ports::{KeyValueStore, ManualReader, PackStore, ProgressStore};
use super::records::{BrandingInput, BrandingRecord, CardInput, PackInput, PackRecord};
use crate::domain::model::{cards_of, CustomCard, Pack};

pub const DEFAULT_SCHOOL: &str = "I.T.S. \"E. Alessandrini\"";
pub const DEFAULT_PLACE: &str = "Montesilvano (PE)";

pub fn pack_record(p: &Pack) -> PackRecord {
    PackRecord { id: p.id.clone(), title: p.title.clone(), subtitle: p.subtitle.clone(), event: p.event.clone(), event_date: p.event_date,
                 has_source: p.has_source, chapter_count: p.chapters.len(), card_count: cards_of(p).len(), custom_cards: p.cards.len() }
}

pub struct LibraryService {
    pub packs: Box<dyn PackStore>,
    pub manuals: Box<dyn ManualReader>,
    pub new_id: Box<dyn Fn() -> String>,
}

impl LibraryService {
    pub fn packs(&self) -> Vec<PackRecord> {
        let mut all = self.packs.list();
        all.sort_by_key(|p| p.title.to_lowercase());
        all.iter().map(pack_record).collect()
    }

    pub fn active(&self, settings: &dyn KeyValueStore) -> Option<PackRecord> {
        let packs = self.packs();
        let wanted = settings.get("active_pack");
        packs.iter().find(|p| Some(&p.id) == wanted.as_ref()).cloned().or_else(|| packs.first().cloned())
    }

    pub fn set_active(&self, settings: &dyn KeyValueStore, id: &str) -> AppResult {
        self.packs.load(id)?;
        settings.set("active_pack", Some(id));
        Ok(())
    }

    fn unique_id(&self, wanted: &str) -> String {
        let base = crate::domain::model::slug(wanted);
        let base = if base.is_empty() { "pack".to_string() } else { base };
        let taken: Vec<String> = self.packs.list().into_iter().map(|p| p.id).collect();
        let (mut candidate, mut n) = (base.clone(), 2);
        while taken.contains(&candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        candidate
    }

    /// pack from a json pack | competition manual (pdf) ; same material again keeps the student's cards, date, progress
    pub fn import_file(&self, settings: &dyn KeyValueStore, path: &str, replace_existing: bool) -> AppResult<PackRecord> {
        let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (mut pack, source) = match ext.as_str() {
            "pdf" => (self.manuals.read(path)?, Some(path)),
            "json" => (self.packs.read_file(path)?, None),
            _ => return Err(AppError::format("Pick a study pack (.json) or a competition manual (.pdf).", &[])),
        };
        if let Some(existing) = self.packs.list().into_iter().find(|p| p.id == pack.id) {
            if replace_existing {
                let mut cards = existing.cards.clone();
                cards.extend(pack.cards.iter().filter(|c| !existing.cards.iter().any(|e| e.id == c.id)).cloned());
                pack.cards = cards;
                pack.event_date = pack.event_date.or(existing.event_date);
            } else {
                pack.id = self.unique_id(&pack.id);
            }
        }
        let stored = self.packs.save(&pack, source)?;
        settings.set("active_pack", Some(&stored.id));
        Ok(pack_record(&stored))
    }

    pub fn attach_source(&self, id: &str, pdf: &str) -> AppResult<PackRecord> {
        if !pdf.to_lowercase().ends_with(".pdf") {
            return Err(AppError::format("The original material has to be a PDF.", &[]));
        }
        let pack = self.packs.load(id)?;
        Ok(pack_record(&self.packs.save(&pack, Some(pdf))?))
    }

    pub fn source_path(&self, id: &str) -> Option<String> {
        self.packs.source_path(id)
    }

    pub fn export(&self, id: &str, path: &str) -> AppResult {
        self.packs.write_file(&self.packs.load(id)?, path)
    }

    pub fn create(&self, settings: &dyn KeyValueStore, data: &PackInput) -> AppResult<PackRecord> {
        let title = data.title.trim();
        if title.is_empty() {
            return Err(AppError::invalid("Give the pack a name."));
        }
        let pack = Pack { id: self.unique_id(title), title: title.into(), subtitle: data.subtitle.trim().into(), event: data.event.trim().into(),
                          event_date: data.event_date, ..Default::default() };
        let stored = self.packs.save(&pack, None)?;
        settings.set("active_pack", Some(&stored.id));
        Ok(pack_record(&stored))
    }

    pub fn update(&self, id: &str, data: &PackInput) -> AppResult<PackRecord> {
        if data.title.trim().is_empty() {
            return Err(AppError::invalid("Give the pack a name."));
        }
        let pack = Pack { title: data.title.trim().into(), subtitle: data.subtitle.trim().into(), event: data.event.trim().into(), event_date: data.event_date,
                          ..self.packs.load(id)? };
        Ok(pack_record(&self.packs.save(&pack, None)?))
    }

    pub fn delete(&self, progress: &dyn ProgressStore, id: &str) -> AppResult {
        self.packs.load(id)?;
        self.packs.delete(id);
        progress.reset(id);
        Ok(())
    }

    pub fn add_card(&self, id: &str, data: &CardInput) -> AppResult<PackRecord> {
        if data.front.trim().is_empty() || data.back.trim().is_empty() {
            return Err(AppError::invalid("A card needs both a question and an answer."));
        }
        let mut pack = self.packs.load(id)?;
        if !data.chapter_id.is_empty() && pack.chapter(&data.chapter_id).is_none() {
            return Err(AppError::not_found("There's no chapter {id}.", &[("id", &data.chapter_id)]));
        }
        pack.cards.push(CustomCard { id: (self.new_id)(), front: data.front.trim().into(), back: data.back.trim().into(), chapter_id: data.chapter_id.clone() });
        Ok(pack_record(&self.packs.save(&pack, None)?))
    }

    pub fn delete_card(&self, id: &str, card_id: &str) -> AppResult<PackRecord> {
        let mut pack = self.packs.load(id)?;
        let own = card_id.strip_prefix("u:").unwrap_or(card_id);
        pack.cards.retain(|c| c.id != own);
        Ok(pack_record(&self.packs.save(&pack, None)?))
    }

    pub fn branding(&self, settings: &dyn KeyValueStore) -> BrandingRecord {
        let get = |k: &str, d: &str| settings.get(k).filter(|v| !v.is_empty()).unwrap_or_else(|| d.into());
        BrandingRecord { school: get("school", DEFAULT_SCHOOL), place: get("place", DEFAULT_PLACE), logo: settings.get("school_logo").filter(|v| !v.is_empty()) }
    }

    pub fn set_branding(&self, settings: &dyn KeyValueStore, data: &BrandingInput) -> BrandingRecord {
        let opt = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        settings.set("school", opt(&data.school).as_deref());
        settings.set("place", opt(&data.place).as_deref());
        settings.set("school_logo", data.logo.as_deref().filter(|l| !l.is_empty()));
        self.branding(settings)
    }
}
