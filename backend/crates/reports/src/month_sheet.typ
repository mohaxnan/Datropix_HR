// The monthly attendance sheet of a legal entity (T-0149, spec ux/15 §12). Part of the code, never
// tenant text: every value arrives in `sys.inputs` and is typeset as text. Inputs: title, company,
// period, status, draft (string or none: printed on every page), meta (lines of [label, value]
// pairs), banners, people ([columns, rows]), decisions ([title, columns, rows, empty]), boxes (titles
// of the signature lines), box_line, foot, page ([before, between]).
//
// The company, the month, the status and the draft mark are in the page header, so every page says
// them; the column headings repeat on every page. A row is never split.
#let d = sys.inputs

#set document(title: d.title)
#set page(
  paper: "a4",
  flipped: true,
  margin: (x: 10mm, top: 27mm, bottom: 16mm),
  header-ascent: 3mm,
  footer-descent: 3mm,
  header: {
    grid(
      columns: (1fr, auto),
      column-gutter: 8mm,
      row-gutter: 2mm,
      text(size: 11pt, d.company), text(size: 12pt, d.title),
      text(size: 9pt, d.status), text(size: 9pt, d.period),
    )
    if d.draft != none {
      align(center, text(size: 10.5pt, weight: "bold", d.draft))
    }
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
#set text(font: ("noto naskh arabic", "open sans"), size: 8.5pt, lang: "ar", dir: rtl)
#set par(leading: 0.55em, spacing: 0.6em)
#set table.cell(breakable: false)

#let rule = 0.5pt + luma(110)

#for pairs in d.meta {
  grid(
    columns: (1fr,) * pairs.len(),
    column-gutter: 4mm,
    ..pairs.map(p => [#text(fill: luma(70), p.at(0) + ":") #p.at(1)]),
  )
}
#for banner in d.banners {
  block(width: 100%, inset: 5pt, stroke: 0.8pt, align(center, banner))
}

#let headings(columns) = table.header(
  repeat: true,
  ..columns.map(c => table.cell(fill: luma(235), align: center + horizon, text(size: 7.5pt, c))),
)

// Number, code, name, 13 numbers, state.
#table(
  columns: (8mm, 18mm, 1.6fr) + (12.5mm,) * 13 + (1fr,),
  align: (x, y) => if x in (1, 2, 16) { start + horizon } else { center + horizon },
  stroke: rule,
  inset: (x: 3pt, y: 3.5pt),
  headings(d.people.columns),
  ..d.people.rows.flatten().map(c => [#c]),
)

#block(above: 6mm, below: 3mm, sticky: true, text(size: 10.5pt, d.decisions.title))
#if d.decisions.rows.len() == 0 {
  d.decisions.empty
} else {
  // Code, name, day, type, decision, minutes, reason, who, when.
  table(
    columns: (18mm, 1.3fr, 21mm, 27mm, 33mm, 14mm, 1.6fr, 1fr, 31mm),
    align: start + horizon,
    stroke: rule,
    inset: (x: 3pt, y: 3.5pt),
    headings(d.decisions.columns),
    ..d.decisions.rows.flatten().map(c => [#c]),
  )
}

#block(above: 7mm, breakable: false, width: 100%, grid(
  columns: (1fr,) * d.boxes.len(),
  column-gutter: 6mm,
  ..d.boxes.map(title => block(width: 100%, height: 22mm, inset: 6pt, stroke: rule, {
    title
    v(1fr)
    text(size: 8pt, fill: luma(70), d.box_line)
  })),
))
