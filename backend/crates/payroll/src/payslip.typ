// Payslip layout (card T-0126). Part of the code, never tenant text: every value arrives in
// `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"), title, company,
// draft (string, empty when the run is locked), facts (array of [label, value]), sections (array of
// {title, rows: array of [label, detail, amount], total_label, total}), net_label, net, currency,
// notes (array of strings), footer.
#let d = sys.inputs
#let rtl-text = d.lang == "ar"

#set document(title: d.title)
#set page(paper: "a4", margin: (x: 1.8cm, top: 1.8cm, bottom: 2cm))
#set text(
  // The bundled faces (documents::FONT_FAMILIES): Arabic first, Latin for the rest.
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
#if d.draft != "" {
  align(center, block(inset: 6pt, stroke: 0.8pt, text(size: 11pt, d.draft)))
}
#v(0.4em)

#table(
  columns: (auto, 1fr, auto, 1fr),
  stroke: none,
  inset: (x: 4pt, y: 3pt),
  ..d.facts.map(f => (text(fill: luma(90), f.at(0)), f.at(1))).flatten(),
)
#v(0.6em)

#for section in d.sections {
  block(breakable: true, width: 100%)[
    #text(size: 11.5pt, section.title)
    #table(
      columns: (1fr, auto, auto),
      stroke: (x, y) => (bottom: 0.2pt + luma(200)),
      inset: (x: 5pt, y: 4pt),
      align: (start, center, end),
      ..section.rows.map(r => (r.at(0), text(fill: luma(90), r.at(1)), r.at(2))).flatten(),
      text(section.total_label), [], text(section.total),
    )
  ]
  v(0.4em)
}

#block(width: 100%, inset: 8pt, stroke: 0.8pt)[
  #grid(
    columns: (1fr, auto),
    text(size: 13pt, d.net_label),
    text(size: 13pt)[#d.net #d.currency],
  )
]

#if d.notes.len() > 0 {
  v(0.6em)
  for note in d.notes {
    par(text(size: 9pt, fill: luma(70), note))
  }
}

#place(bottom + start, text(size: 8.5pt, fill: luma(90), d.footer))
