//! report -> a4 pdf (portrait | landscape), manrope ; groups, rows, sums, totals

use std::collections::HashMap;
use std::path::Path;

use genpdf::elements::{Break, Paragraph, TableLayout};
use genpdf::fonts::{FontData, FontFamily};
use genpdf::style::Style;
use genpdf::Element;

use super::format::format_cell;
use super::i18n::{plural, t};
use crate::application::records::{FieldType, ReportView, Val};

const REGULAR: &[u8] = include_bytes!("../../../kit/assets/Manrope-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../kit/assets/Manrope-Bold.ttf");

fn font(data: &[u8]) -> Result<FontData, String> {
    FontData::new(data.to_vec(), None).map_err(|e| e.to_string())
}

pub fn write(title: &str, view: &ReportView, types: &HashMap<String, (Option<FieldType>, String)>, landscape: bool, path: &Path) -> Result<(), String> {
    let family = FontFamily { regular: font(REGULAR)?, bold: font(BOLD)?, italic: font(REGULAR)?, bold_italic: font(BOLD)? };
    let mut doc = genpdf::Document::new(family);
    doc.set_title(title);
    doc.set_paper_size(if landscape { genpdf::Size::new(297, 210) } else { genpdf::PaperSize::A4.into() });
    let mut deco = genpdf::SimplePageDecorator::new();
    deco.set_margins(15);
    doc.set_page_decorator(deco);
    doc.set_font_size(10);
    doc.push(Paragraph::new(title).styled(Style::new().bold().with_font_size(18)));
    doc.push(Break::new(1));
    let fmt = |c: &str, v: &Val| {
        let (ft, cur) = types.get(c).cloned().unwrap_or((None, String::new()));
        format_cell(v, ft, &cur)
    };
    let n = view.columns.len().max(1);
    for g in &view.groups {
        if !view.group_by.is_empty() {
            doc.push(Paragraph::new(format!("{}: {}", view.group_by, fmt(&view.group_by, &g.key))).styled(Style::new().bold().with_font_size(13)));
        }
        let mut table = TableLayout::new(vec![1; n]);
        let mut head = table.row();
        for c in &view.columns {
            head = head.element(Paragraph::new(c.as_str()).styled(Style::new().bold()).padded(1));
        }
        head.push().map_err(|e| e.to_string())?;
        for r in &g.rows {
            let mut row = table.row();
            for (c, v) in view.columns.iter().zip(r) {
                row = row.element(Paragraph::new(fmt(c, v)).padded(1));
            }
            row.push().map_err(|e| e.to_string())?;
        }
        if !view.group_by.is_empty() && g.sums.iter().any(|s| !s.is_null()) {
            let mut row = table.row();
            for (c, v) in view.columns.iter().zip(&g.sums) {
                row = row.element(Paragraph::new(fmt(c, v)).styled(Style::new().bold()).padded(1));
            }
            row.push().map_err(|e| e.to_string())?;
        }
        doc.push(table);
        doc.push(Break::new(1));
    }
    if view.totals.iter().any(|s| !s.is_null()) {
        let parts: Vec<String> = view.columns.iter().zip(&view.totals).filter(|(_, v)| !v.is_null()).map(|(c, v)| format!("{c}: {}", fmt(c, v))).collect();
        doc.push(Paragraph::new(format!("{} · {}", t("Total"), parts.join(" · "))).styled(Style::new().bold()));
    }
    doc.push(Paragraph::new(plural(view.row_count, "row", None)));
    doc.render_to_file(path).map_err(|e| e.to_string())
}
