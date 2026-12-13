// Loan statement / repayment certificate layout (card T-0154). Part of the code, never tenant
// text: every value arrives in `sys.inputs` as a string and is typeset as text. Inputs: lang
// ("ar" | "en"), title, company, facts (array of [label, value]), headers (array of 3 strings),
// rows (array of [month, amount, state]), totals (array of [label, value]), footer.
#let d = sys.inputs
#let rtl-text = d.lang == "ar"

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
#v(0.4em)

#table(
  columns: (auto, 1fr, auto, 1fr),
  stroke: none,
  inset: (x: 4pt, y: 3pt),
  ..d.facts.map(f => (text(fill: luma(90), f.at(0)), f.at(1))).flatten(),
)
#v(0.6em)

#table(
  columns: (1fr, auto, 1fr),
  stroke: (x, y) => (bottom: 0.2pt + luma(200)),
  inset: (x: 5pt, y: 4pt),
  align: (start, end, start),
  ..d.headers.map(h => text(fill: luma(70), h)),
  ..d.rows.map(r => (r.at(0), r.at(1), r.at(2))).flatten(),
)
#v(0.6em)

#block(width: 100%, inset: 8pt, stroke: 0.8pt)[
  #table(
    columns: (1fr, auto),
    stroke: none,
    inset: (x: 2pt, y: 3pt),
    ..d.totals.map(t => (t.at(0), t.at(1))).flatten(),
  )
]

#place(bottom + start, text(size: 8.5pt, fill: luma(90), d.footer))
