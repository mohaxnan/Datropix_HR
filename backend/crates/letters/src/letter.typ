// HR letter layout (card T-0123). Part of the code, never tenant text: every value arrives in
// `sys.inputs` as a string and is typeset as text. Inputs: lang ("ar" | "en"), company, date_label,
// date, ref_label, reference, title, paragraphs (array of arrays of lines), sign, verify_label,
// verify_url, code, qr (SVG document). Optional (T-0176): header and footer (arrays of lines, printed
// above the title and under the signature line), watermark (a preview mark across every page). An
// empty code prints no verification block (previews). From page 2 on the company and the reference
// repeat in the top margin, so page 1 of a one-page letter is as before.
#let d = sys.inputs
#let rtl-text = d.lang == "ar"
#let header-lines = d.at("header", default: ())
#let footer-lines = d.at("footer", default: ())
#let watermark = d.at("watermark", default: "")

#set document(title: d.title)
#set page(
  paper: "a4",
  margin: (x: 2.2cm, top: 2cm, bottom: 2.4cm),
  background: if watermark != "" { rotate(-35deg, text(size: 40pt, fill: luma(210), watermark)) },
  header: context {
    if counter(page).get().first() > 1 {
      text(size: 9pt, grid(
        columns: (1fr, auto),
        align(start, d.company),
        align(end)[#d.ref_label: #d.reference],
      ))
    }
  },
)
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
#if header-lines.len() > 0 {
  par(header-lines.join(linebreak()))
  v(0.6em)
}
#align(center, text(size: 16pt, d.title))
#v(1em)

#for lines in d.paragraphs {
  par(lines.join(linebreak()))
}

#v(2.2em)
#d.sign
#if footer-lines.len() > 0 {
  v(1.2em)
  text(size: 10pt, footer-lines.join(linebreak()))
}
#v(3.5em)

#if d.code != "" {
  place(bottom + start, grid(
    columns: (auto, 1fr),
    column-gutter: 1em,
    image(bytes(d.qr), format: "svg", width: 2.6cm),
    align(start + horizon, text(size: 9pt)[#d.verify_label \ #d.verify_url \ #d.code]),
  ))
}
