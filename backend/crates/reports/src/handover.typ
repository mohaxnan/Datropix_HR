// The salary handover sheet (card T-0168). Part of the code, never tenant text: every value arrives
// in `sys.inputs` and is typeset as text. Inputs: lang ("ar" | "en"), title, company, meta (two lines
// of [label, value] pairs), banners (strings: review copy, partial coverage), columns (headings),
// rows (arrays of cells: number, code, name, department, gross, deductions, net), none (one flag per
// row: nothing to hand over), none_label, sign (true = signature and date columns), per_employee (true =
// one page for each row, no total), total ([label, gross, deductions, net]), due (string), boxes
// (titles), box_line, foot, page ([before, between]).
//
// The whole sheet is ONE table: its header (entity, title, month, reference, banners, headings)
// repeats on every page. A row is never split. The narrow first column is empty; its last cell spans
// the last employee row and the closing rows and cannot break, which keeps the total and the three
// boxes on a page with at least one employee.
#let d = sys.inputs
#let rtl-text = d.lang == "ar"

#set document(title: d.title)
#set page(
  paper: "a4",
  flipped: true,
  margin: (x: 12mm, top: 12mm, bottom: 18mm),
  footer-descent: 3mm,
  footer: {
    line(length: 100%, stroke: 0.4pt + luma(120))
    v(-0.5em)
    grid(
      columns: (1fr, auto),
      column-gutter: 8mm,
      text(size: 8.5pt, d.foot),
      text(size: 8.5pt, context [#d.page.at(0) #counter(page).display("1") #d.page.at(1) #counter(page).final().first()]),
    )
  },
)
#set text(
  // The bundled faces (documents::FONT_FAMILIES): Arabic first, Latin for the rest.
  font: ("noto naskh arabic", "open sans"),
  size: 9.5pt,
  lang: d.lang,
  dir: if rtl-text { rtl } else { ltr },
)
#set par(leading: 0.6em, spacing: 0.6em)
#set table.cell(breakable: false)

// Amounts read left to right and line up on the right in both languages (a minus stays in front).
#let amount(value) = align(right, { set text(dir: ltr); value })
#let small(body) = text(size: 8pt, fill: luma(70), body)

#let heading-block = block(width: 100%, {
  grid(
    columns: (1fr, auto),
    column-gutter: 8mm,
    align(start + horizon, text(size: 12pt, d.company)),
    align(end + horizon, text(size: 14pt, d.title)),
  )
  for pairs in d.meta {
    grid(
      columns: (1fr,) * pairs.len(),
      column-gutter: 4mm,
      ..pairs.map(p => [#text(fill: luma(70), p.at(0) + ":") #p.at(1)]),
    )
  }
  for banner in d.banners {
    block(width: 100%, inset: 5pt, stroke: 0.8pt, align(center, banner))
  }
  v(1.5mm)
})

#let widths = (0pt, 11mm, 24mm, 1.5fr, 1fr, 27mm, 25mm, 27mm) + if d.sign { (46mm, 25mm) } else { () }
#let last = widths.len() - 1
#let wide(..options, body) = table.cell(colspan: last, stroke: none, inset: (x: 0pt, y: 4pt), align: start, ..options, body)
#let rule = 0.5pt + luma(110)

#let header = table.header(
  repeat: true,
  table.cell(stroke: none, inset: 0pt)[],
  wide(heading-block),
  table.cell(stroke: none, inset: 0pt)[],
  ..d.columns.map(c => table.cell(fill: luma(235), align: center + horizon, text(size: 9pt, c))),
)

#let employee(index) = {
  let cells = d.rows.at(index)
  let nothing = d.none.at(index)
  (
    // Room to sign: a row is at least 10 mm high; a long name makes its own row taller.
    table.cell(inset: (x: 2pt, y: 0pt), box(width: 100%, height: 10mm, align(center + horizon, cells.at(0)))),
    ..cells.slice(1, 4).map(c => [#c]),
    amount(cells.at(4)),
    amount(cells.at(5)),
    if nothing and not d.sign { amount(cells.at(6)); small(d.none_label) } else { amount(cells.at(6)) },
    ..if d.sign { (if nothing { small(d.none_label) } else [], []) },
  )
}

#let sheet(..rows) = table(
  columns: widths,
  align: start + horizon,
  stroke: (x, y) => if x == 0 { none } else { rule },
  inset: (x, y) => if x == 0 { 0pt } else { (x: 5pt, y: 4pt) },
  header,
  ..rows,
)

// The hidden first cell; with `rowspan` it keeps its rows on one page.
#let spine(rowspan: 1) = table.cell(rowspan: rowspan, stroke: none, inset: 0pt)[]

#if d.per_employee {
  for index in range(d.rows.len()) {
    if index > 0 { pagebreak() }
    sheet(spine(), ..employee(index))
  }
} else {
  let count = d.rows.len()
  let closing = if d.sign { 4 } else { 3 }
  let total = d.total
  sheet(
    ..range(count - 1).map(index => (spine(), ..employee(index))).flatten(),
    spine(rowspan: closing),
    ..employee(count - 1),
    table.cell(colspan: 4, fill: luma(235), total.at(0)),
    ..total.slice(1).map(t => table.cell(fill: luma(235), amount(t))),
    ..if d.sign { (table.cell(colspan: 2, fill: luma(235))[],) },
    wide(text(size: 10.5pt, d.due)),
    ..if d.sign {
      (
        wide(grid(
          columns: (1fr, 1fr, 1fr),
          column-gutter: 6mm,
          ..d.boxes.map(title => block(width: 100%, height: 24mm, inset: 6pt, stroke: rule, {
            title
            v(1fr)
            small(d.box_line)
          })),
        )),
      )
    },
  )
}
