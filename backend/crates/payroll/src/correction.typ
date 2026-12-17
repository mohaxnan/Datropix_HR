// The paper of a payslip correction (card T-0203). Part of the code, never tenant text: every value arrives
// in `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"), title, company, banner
// (string, empty = none), facts (array of [label, value]), head (array of 4 column titles), rows (array of
// [label, paid, right, difference]), totals (the same, printed heavier), net_label, net, currency,
// reason_label, reason, notes (array of strings), signatures (array of strings), footer.
#let rtl-text = sys.inputs.lang == "ar"
#let d = sys.inputs

#set document(title: d.title)
#set page(paper: "a4", margin: (x: 1.8cm, top: 1.8cm, bottom: 2cm))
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
#if d.banner != "" {
  align(center, block(inset: 6pt, stroke: 0.8pt, text(size: 11pt, d.banner)))
}
#v(0.4em)

#table(
  columns: (auto, 1fr, auto, 1fr),
  stroke: none,
  inset: (x: 4pt, y: 3pt),
  ..d.facts.map(f => (text(fill: luma(90), f.at(0)), f.at(1))).flatten(),
)
#v(0.6em)

#table(
  columns: (1fr, auto, auto, auto),
  stroke: (x, y) => (bottom: 0.2pt + luma(200)),
  inset: (x: 6pt, y: 5pt),
  align: (start, end, end, end),
  table.header(..d.head.map(h => text(fill: luma(90), h))),
  ..d.rows.flatten(),
  table.hline(stroke: 0.6pt),
  ..d.totals.map(r => r.map(c => text(size: 11.5pt, c))).flatten(),
)
#v(0.4em)

#block(width: 100%, inset: 8pt, stroke: 0.8pt)[
  #grid(
    columns: (1fr, auto),
    text(size: 13pt, d.net_label),
    text(size: 13pt)[#d.net #d.currency],
  )
]
#v(0.6em)

#text(fill: luma(90), d.reason_label)
#par(d.reason)

#if d.notes.len() > 0 {
  v(0.4em)
  for note in d.notes {
    par(text(size: 9.5pt, note))
  }
}

#v(2.2em)
#grid(
  columns: d.signatures.map(_ => 1fr),
  column-gutter: 1.2cm,
  ..d.signatures.map(s => block(width: 100%, stroke: (top: 0.5pt), inset: (top: 5pt), text(size: 9.5pt, s))),
)

#place(bottom + start, text(size: 8.5pt, fill: luma(90), d.footer))
