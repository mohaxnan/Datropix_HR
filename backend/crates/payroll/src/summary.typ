// The run summary of a payroll run (card T-0244 S9). Part of the code, never tenant text: every value arrives in
// `sys.inputs` as a string and is typeset as text. No employee is named: totals and counts only. Inputs: lang
// ("ar" | "en"), title, company, banner (string on every page, empty = none), facts (array of [label, value]),
// sections (array of {title, head (array of column titles), rows (array of arrays of the same length)}: the first
// column reads as text, the others are figures), footer.
#let rtl-text = sys.inputs.lang == "ar"
#let d = sys.inputs

#set document(title: d.title)
#set page(
  paper: "a4",
  margin: (x: 1.8cm, top: 2cm, bottom: 2cm),
  header: if d.banner != "" { align(center, text(size: 9.5pt, d.banner)) },
  footer: text(size: 8.5pt, fill: luma(90), d.footer),
)
#set text(
  font: ("noto naskh arabic", "open sans"),
  size: 10.5pt,
  lang: d.lang,
  dir: if rtl-text { rtl } else { ltr },
)
#set par(leading: 0.7em, spacing: 0.9em)

#grid(
  columns: (1fr, auto),
  align(start + horizon, text(size: 14pt, d.company)),
  align(end + horizon, text(size: 16pt, d.title)),
)
#line(length: 100%, stroke: 0.6pt)
#v(0.3em)

#table(
  columns: (auto, 1fr, auto, 1fr),
  stroke: none,
  inset: (x: 4pt, y: 3pt),
  ..d.facts.map(f => (text(fill: luma(90), f.at(0)), f.at(1))).flatten(),
)

#for s in d.sections [
  #v(0.6em)
  #block(breakable: true, width: 100%)[
    #text(size: 12pt, s.title)
    #table(
      columns: (1fr,) + (auto,) * (s.head.len() - 1),
      stroke: (x, y) => (bottom: 0.2pt + luma(200)),
      inset: (x: 6pt, y: 4pt),
      align: (x, y) => if x == 0 { start } else { end },
      table.header(..s.head.map(h => text(fill: luma(90), h))),
      ..s.rows.flatten(),
    )
  ]
]
