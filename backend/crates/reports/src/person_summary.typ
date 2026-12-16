// The printed summary of one person's file (card T-0210). Part of the code, never tenant text: every value
// arrives in `sys.inputs` and is typeset as text. Inputs: lang ("ar" | "en"), title, company, name, code
// ([label, value]), printed ([label, value]), sections (each: title, pairs = [label, value] rows, columns =
// headings, rows = arrays of cells, none = the words for "nothing recorded"), foot, page ([before, between]).
#let d = sys.inputs

#set document(title: d.title)
#set page(
  paper: "a4",
  margin: (x: 18mm, top: 16mm, bottom: 18mm),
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
  size: 10pt,
  lang: d.lang,
  dir: if d.lang == "ar" { rtl } else { ltr },
)
#set par(leading: 0.65em, spacing: 0.65em)
#set table.cell(breakable: false)

#let rule = 0.5pt + luma(150)
#let label(body) = text(fill: luma(70), body)

#grid(
  columns: (1fr, auto),
  column-gutter: 8mm,
  align(start + horizon, text(size: 11pt, d.company)),
  align(end + horizon, text(size: 14pt, d.title)),
)
#v(1mm)
#text(size: 13pt, d.name)

#grid(
  columns: (1fr, 1fr),
  column-gutter: 6mm,
  [#label(d.code.at(0) + ":") #d.code.at(1)],
  [#label(d.printed.at(0) + ":") #d.printed.at(1)],
)

#for section in d.sections {
  v(3mm)
  // The heading stays with the first rows under it.
  block(width: 100%, sticky: true, inset: (x: 5pt, y: 4pt), fill: luma(235), text(size: 11pt, section.title))
  if section.pairs.len() > 0 {
    table(
      columns: (42mm, 1fr),
      align: start + horizon,
      stroke: (x, y) => (bottom: rule),
      inset: (x: 5pt, y: 4pt),
      ..section.pairs.map(p => (label(p.at(0)), [#p.at(1)])).flatten(),
    )
  } else if section.rows.len() > 0 {
    table(
      columns: (1fr,) * section.columns.len(),
      align: start + horizon,
      stroke: rule,
      inset: (x: 5pt, y: 4pt),
      table.header(..section.columns.map(c => label(c))),
      ..section.rows.flatten().map(c => [#c]),
    )
  } else {
    block(inset: (x: 5pt), label(section.none))
  }
}
