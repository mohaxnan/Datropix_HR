// One request with its decisions (T-0206). Part of the code, never tenant text: every value arrives in
// `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"), company (string or none),
// title, number, status,
// facts (array of [label, value]), details ([title, rows of [label, value], empty, note or none]),
// decisions ([title, columns (4), rows of 4]), foot, page ([before, between]).
#let d = sys.inputs
#let arabic = d.lang == "ar"

#set document(title: d.title)
#set page(
  paper: "a4",
  margin: (x: 16mm, top: 16mm, bottom: 18mm),
  footer-descent: 4mm,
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
  size: 10pt,
  lang: d.lang,
  dir: if arabic { rtl } else { ltr },
)
#set par(leading: 0.65em, spacing: 0.8em)

#let pairs(rows) = table(
  columns: (45mm, 1fr),
  stroke: (x, y) => (bottom: 0.2pt + luma(200)),
  inset: (x: 4pt, y: 4pt),
  ..rows.map(r => (text(fill: luma(80), r.at(0)), text(r.at(1)))).flatten(),
)
#let part(title) = block(above: 7mm, below: 3mm, sticky: true, text(size: 12pt, title))

#if d.company != none { block(below: 4mm, text(size: 11pt, d.company)) }
#grid(
  columns: (1fr, auto),
  column-gutter: 8mm,
  row-gutter: 2mm,
  text(size: 15pt, d.title), text(size: 11pt, d.number),
  text(size: 11pt, d.status), [],
)
#line(length: 100%, stroke: 0.6pt)

#pairs(d.facts)

#part(d.details.title)
#if d.details.rows.len() == 0 { text(d.details.empty) } else { pairs(d.details.rows) }
#if d.details.note != none {
  block(above: 3mm, text(size: 9pt, fill: luma(70), d.details.note))
}

// When, what, who, comment. A row may break: a comment can be 2,000 characters.
#part(d.decisions.title)
#table(
  columns: (31mm, 1.1fr, 1.1fr, 1.4fr),
  align: start + top,
  stroke: 0.4pt + luma(150),
  inset: (x: 4pt, y: 4pt),
  table.header(
    repeat: true,
    ..d.decisions.columns.map(c => table.cell(fill: luma(235), text(size: 9pt, c))),
  ),
  ..d.decisions.rows.flatten().map(c => text(size: 9pt, c)),
)
