//! A wide table as a PDF (T-0280 S5), for the table of a run ([`crate::run_table`]) and the notes of its people
//! ([`crate::run_note_files`]). A table wider than the page is cut into parts that follow each other; each repeats the first
//! columns, which say who a row is about, and ends with the total. Typeset by the `documents` crate with `print_table.typ`.

use documents::RenderError;
use kernel::AppError;
use serde_json::{Value, json};

use crate::payslip_pdf::Place;

/// The layout (Typst source, part of the code).
const LAYOUT: &str = include_str!("print_table.typ");
/// Between the margins of A4 landscape, in tenths of a millimetre.
pub(crate) const PAGE_WIDTH: u32 = 2_770;

/// One column: its heading, the band above it, its width in tenths of a millimetre, and whether it holds figures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Column {
    pub head: String,
    /// The place of its band in [`Printed::bands`].
    pub band: usize,
    pub width: u32,
    pub figures: bool,
}

/// Everything the paper shows; every value as it is printed.
#[derive(Debug, Clone)]
pub(crate) struct Printed {
    pub ar: bool,
    pub title: String,
    /// Beside the title on every page: what the table is about.
    pub subject: String,
    /// On every page, empty = none: that the figures are not final.
    pub mark: String,
    pub notes: Vec<String>,
    /// The names of the bands over the columns; empty = no row of bands.
    pub bands: Vec<String>,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    /// Empty = none.
    pub total: Vec<String>,
    /// How many of the first columns every part repeats.
    pub repeated: usize,
    /// A row may be longer than a page (free text).
    pub long_rows: bool,
    pub foot: String,
}

impl Printed {
    /// The columns of each part, by place: the repeated ones, then as many as fit beside them.
    fn parts(&self) -> Vec<Vec<usize>> {
        let first: Vec<usize> = (0..self.repeated.min(self.columns.len())).collect();
        let width = |index: usize| self.columns[index].width;
        let taken: u32 = first.iter().map(|index| width(*index)).sum();
        let mut parts = vec![first.clone()];
        let mut used = taken;
        for index in first.len()..self.columns.len() {
            let last = parts.len() - 1;
            if used + width(index) > PAGE_WIDTH && parts[last].len() > first.len() {
                parts.push(first.clone());
                used = taken;
            }
            used += width(index);
            let last = parts.len() - 1;
            parts[last].push(index);
        }
        parts
    }

    /// How many cells are typeset, with the repeated ones.
    pub(crate) fn cells(&self) -> usize {
        self.rows.len() * self.parts().iter().map(Vec::len).sum::<usize>()
    }

    fn inputs(&self) -> Value {
        let parts = self.parts();
        let count = parts.len();
        let shown: Vec<Value> = parts
            .iter()
            .enumerate()
            .map(|(index, columns)| {
                let pick = |row: &Vec<String>| -> Vec<String> {
                    columns
                        .iter()
                        .filter_map(|column| row.get(*column).cloned())
                        .collect()
                };
                let title = match (count, self.ar) {
                    (..=1, _) => String::new(),
                    (_, true) => format!("الأعمدة: الجزء {} من {count}", index + 1),
                    (_, false) => format!("Columns: part {} of {count}", index + 1),
                };
                json!({
                    "title": title,
                    "widths": columns.iter().map(|c| self.columns[*c].width).collect::<Vec<_>>(),
                    "figures": columns.iter().map(|c| self.columns[*c].figures).collect::<Vec<_>>(),
                    "bands": self.bands_over(columns),
                    "heads": columns.iter().map(|c| self.columns[*c].head.as_str()).collect::<Vec<_>>(),
                    "long": self.long_rows,
                    "rows": self.rows.iter().map(pick).collect::<Vec<_>>(),
                    "total": pick(&self.total),
                })
            })
            .collect();
        json!({
            "lang": if self.ar { "ar" } else { "en" },
            "title": self.title,
            "subject": self.subject,
            "mark": self.mark,
            "notes": self.notes,
            "parts": shown,
            "foot": self.foot,
            "page": if self.ar { ["صفحة", "من"] } else { ["Page", "of"] },
        })
    }

    /// The cells of the bands over the columns of one part.
    fn bands_over(&self, columns: &[usize]) -> Vec<Value> {
        if self.bands.is_empty() {
            return Vec::new();
        }
        let mut cells: Vec<(usize, usize)> = Vec::new();
        for column in columns {
            let band = self.columns[*column].band;
            match cells.last_mut() {
                Some((last, span)) if *last == band => *span += 1,
                _ => cells.push((band, 1)),
            }
        }
        cells
            .into_iter()
            .map(|(band, span)| json!({ "text": self.bands.get(band), "span": span }))
            .collect()
    }

    /// The file, made outside the async threads; `place` is held until it is there. `too_large`: the answer when it would pass
    /// [`documents::MAX_PDF_BYTES`].
    pub(crate) async fn render(
        self,
        place: Place,
        too_large: fn() -> AppError,
    ) -> Result<Vec<u8>, AppError> {
        let work = move || {
            let _place = place;
            // The tags alone are most of a long table.
            documents::render_pdf_untagged(LAYOUT, &self.inputs())
        };
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| AppError::internal())?
            .map_err(|error| match error {
                RenderError::TooLarge => too_large(),
                // The kind only: never the inputs (personal data).
                error => {
                    tracing::error!(error = %error, "payroll table render failed");
                    AppError::internal()
                }
            })
    }
}

/// A figure as one left-to-right piece: inside Arabic text a sign would stand on the wrong side.
pub(crate) fn figure(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printed(widths: &[u32], rows: usize) -> Printed {
        let columns = widths.iter().enumerate().map(|(index, width)| Column {
            head: format!("عنوان {index}"),
            band: index.saturating_sub(1).min(2),
            width: *width,
            figures: index > 1,
        });
        let row: Vec<String> = widths.iter().map(|_| figure("-1,234,567.89")).collect();
        Printed {
            ar: true,
            title: "جدول الرواتب".to_owned(),
            subject: "يناير 2027".to_owned(),
            mark: "مسودة".to_owned(),
            notes: vec!["ملاحظة".to_owned()],
            bands: ["الموظف", "الراتب الثابت", "الخصومات"]
                .map(str::to_owned)
                .to_vec(),
            columns: columns.collect(),
            rows: vec![row.clone(); rows],
            total: row,
            repeated: 2,
            long_rows: false,
            foot: "أُصدر في 2027-01-31".to_owned(),
        }
    }

    #[test]
    fn a_table_wider_than_the_page_is_cut_into_parts_that_repeat_who_it_is() {
        let narrow = printed(&[200, 420, 1_000], 1);
        assert_eq!(narrow.parts(), [[0, 1, 2]]);
        let wide = printed(&[200, 420, 1_000, 1_000, 150, 1_000, 2_500], 1);
        // 620 + 1,000 + 1,000 + 150 is the page to the last tenth; a column wider than the rest of a page stands alone.
        assert_eq!(
            wide.parts(),
            [vec![0, 1, 2, 3, 4], vec![0, 1, 5], vec![0, 1, 6]]
        );
        assert_eq!(wide.cells(), 11);
        let inputs = wide.inputs();
        assert_eq!(inputs["parts"][1]["title"], "الأعمدة: الجزء 2 من 3");
        assert_eq!(
            inputs["parts"][0]["bands"],
            json!([{ "text": "الموظف", "span": 2 }, { "text": "الراتب الثابت", "span": 1 }, { "text": "الخصومات", "span": 2 }])
        );
        assert_eq!(inputs["parts"][1]["total"].as_array().unwrap().len(), 3);
        // Only the repeated columns: one part.
        assert_eq!(printed(&[200, 420], 1).parts(), [[0, 1]]);
    }

    #[test]
    fn the_headings_and_the_total_are_typeset_over_several_pages() {
        for (ar, rows) in [(true, 120), (false, 1), (true, 0)] {
            let mut table = printed(&[200, 420, 300, 300, 300, 300, 300, 300, 300], rows);
            table.ar = ar;
            let bytes = documents::render_pdf_untagged(LAYOUT, &table.inputs()).unwrap();
            assert!(bytes.starts_with(b"%PDF"));
        }
        let mut notes = printed(&[200, 420, 1_500], 1);
        notes.long_rows = true;
        notes.bands.clear();
        notes.total.clear();
        notes.rows[0][2] = "سطر طويل\nوسطر آخر ".repeat(400);
        assert!(documents::render_pdf_untagged(LAYOUT, &notes.inputs()).is_ok());
    }
}
