// Custody receipts and clearance layout (card T-0154 B2). Part of the code, never tenant text:
// every value arrives in `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" |
// "en"), title, company, facts (array of [label, value]), headers (array of strings, may be empty),
// rows (array of arrays, as long as headers), paragraphs (array of strings), signatures (array of
// labels), signature_hint, reference, footer, qr (SVG document).
#let d = sys.inputs
#let rtl-text = d.lang == "ar"

#set document(title: d.title)
// The text rule comes first: the page footer is set with it too.
#set text(
  font: ("noto naskh arabic", "open sans"),
  size: 11pt,
  lang: d.lang,
  dir: if rtl-text { rtl } else { ltr },
)
#set page(
  paper: "a4",
  margin: (x: 1.8cm, top: 1.8cm, bottom: 3.8cm),
  footer: grid(
    columns: (auto, 1fr),
    column-gutter: 1em,
    image(bytes(d.qr), format: "svg", width: 2.2cm),
    align(start + horizon, text(size: 8.5pt, fill: luma(90))[#d.reference \ #d.footer]),
  ),
)
#set par(leading: 0.75em, spacing: 1em)

#grid(
  columns: (1fr, auto),
  align(start + horizon, text(size: 14pt, d.company)),
  align(end + horizon, text(size: 16pt, d.title)),
)
#line(length: 100%, stroke: 0.6pt)
#v(0.4em)

#table(
  columns: (auto, 1fr),
  stroke: none,
  inset: (x: 4pt, y: 4pt),
  ..d.facts.map(f => (text(fill: luma(90), f.at(0)), f.at(1))).flatten(),
)

#if d.headers.len() > 0 {
  v(0.4em)
  table(
    columns: (1fr,) * d.headers.len(),
    stroke: (x, y) => (bottom: 0.2pt + luma(200)),
    inset: (x: 5pt, y: 4pt),
    align: start,
    table.header(..d.headers.map(h => text(fill: luma(70), h))),
    ..d.rows.flatten(),
  )
}

#v(0.6em)
#for paragraph in d.paragraphs {
  par(paragraph)
}

#v(1.4em)
#block(breakable: false, grid(
  columns: (1fr,) * calc.max(d.signatures.len(), 1),
  column-gutter: 1.5em,
  ..d.signatures.map(s => [#s \ #v(1.6em) #line(length: 100%, stroke: 0.4pt) #text(size: 8.5pt, fill: luma(90), d.signature_hint)]),
))
