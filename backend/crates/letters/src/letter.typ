// HR letter layout (card T-0123). Part of the code, never tenant text: every value arrives in
// `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"), company, date_label,
// date, ref_label, reference, title, paragraphs (array of arrays of lines), sign, verify_label,
// verify_url, code, qr (SVG document).
#let d = sys.inputs
#let rtl-text = d.lang == "ar"

#set document(title: d.title)
#set page(paper: "a4", margin: (x: 2.2cm, top: 2cm, bottom: 2.4cm))
#set text(
  // The bundled faces (documents::FONT_FAMILIES): Arabic first, Latin for the rest.
  font: ("noto naskh arabic", "open sans"),
  size: 12pt,
  lang: d.lang,
  dir: if rtl-text { rtl } else { ltr },
)
#set par(justify: true, leading: 0.85em, spacing: 1.2em)

#grid(
  columns: (1fr, auto),
  align(start + horizon, text(size: 15pt, d.company)),
  align(end + horizon, text(size: 10pt)[#d.date_label: #d.date \ #d.ref_label: #d.reference]),
)
#line(length: 100%, stroke: 0.6pt)
#v(1.4em)
#align(center, text(size: 16pt, d.title))
#v(1em)

#for lines in d.paragraphs {
  par(lines.join(linebreak()))
}

#v(2.2em)
#d.sign
#v(3.5em)

#place(bottom + start, grid(
  columns: (auto, 1fr),
  column-gutter: 1em,
  image(bytes(d.qr), format: "svg", width: 2.6cm),
  align(start + horizon, text(size: 9pt)[#d.verify_label \ #d.verify_url \ #d.code]),
))
