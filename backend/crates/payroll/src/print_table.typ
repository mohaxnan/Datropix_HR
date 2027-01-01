// A wide table on A4 landscape (T-0280 S5): the table of a payroll run and the notes of the payroll team. Part of the code,
// never tenant text: every value arrives in `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"),
// title, subject (beside the title on every page), mark (string on every page, empty = none), notes (lines above the
// table), parts (array of {title, widths (tenths of a millimetre), figures (array of bool: a column of numbers), bands
// (array of {text, span}, empty = none), heads, long (a row may be longer than a page), rows (arrays of the same length), total (array, empty = none)}), foot,
// page ([before, between]).
//
// A table wider than the page is cut into parts that follow each other; each repeats the columns that say who it is. The
// headings repeat on every page, and a row is never split between two pages unless it is longer than one.
#let d = sys.inputs

#set document(title: d.title)
#set page(
  paper: "a4",
  flipped: true,
  margin: (x: 10mm, top: 21mm, bottom: 15mm),
  header-ascent: 3mm,
  footer-descent: 3mm,
  header: {
    grid(
      columns: (1fr, auto),
      column-gutter: 8mm,
      row-gutter: 2mm,
      text(size: 10pt, d.subject), text(size: 12pt, d.title),
    )
    if d.mark != "" { align(center, text(size: 9.5pt, weight: "bold", d.mark)) }
    line(length: 100%, stroke: 0.4pt + luma(120))
  },
  footer: {
    line(length: 100%, stroke: 0.4pt + luma(120))
    v(-0.5em)
    grid(
      columns: (1fr, auto),
      column-gutter: 8mm,
      text(size: 8pt, d.foot),
      text(size: 8pt, context [#d.page.at(0) #counter(page).display("1") #d.page.at(1) #counter(page).final().first()]),
    )
  },
)
// The bundled faces (documents::FONT_FAMILIES): Arabic first, Latin for the rest.
#set text(
  font: ("noto naskh arabic", "open sans"),
  size: 8pt,
  lang: d.lang,
  dir: if d.lang == "ar" { rtl } else { ltr },
)
#set par(leading: 0.55em, spacing: 0.6em)

#let rule = 0.4pt + luma(150)

#for note in d.notes { par(note) }

#for (index, p) in d.parts.enumerate() {
  if index > 0 { pagebreak() }
  if p.title != "" { block(below: 2mm, text(size: 9pt, p.title)) }
  table(
    columns: p.widths.map(w => w * 0.1mm),
    align: (x, y) => if p.figures.at(x) { end + horizon } else { start + horizon },
    stroke: rule,
    inset: (x: 3pt, y: 3pt),
    table.header(
      repeat: true,
      ..p.bands.map(b => table.cell(colspan: b.span, fill: luma(225), align: center + horizon, b.text)),
      ..p.heads.map(h => table.cell(fill: luma(240), align: center + horizon, text(size: 7.5pt, h))),
    ),
    ..p.rows.flatten().map(c => table.cell(breakable: p.long, c)),
    ..p.total.map(c => table.cell(fill: luma(240), breakable: false, text(weight: "bold", c))),
  )
}
