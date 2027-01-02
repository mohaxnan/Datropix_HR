// Payslip layout (cards T-0126, T-0198): one or more payslips of one run. Part of the code, never
// tenant text: every value arrives in `sys.inputs` as a string and is typeset as text. Inputs: lang
// ("ar" | "en"), title, draft (string, empty when the run is locked; repeated on every page), slips =
// array of {title, company, draft, facts (array of [label, value]), sections (array of {title, rows:
// array of [label, detail, amount], total_label, total}), net_label, net, currency, notes (array of
// strings), footer, and only with unpaid salaries of earlier months: earlier = {rows: array of [label,
// amount], total_label, total}, under the net and not part of it (T-0150), and only with additions to be paid by hand
// outside the run: outside = {title, rows: array of [label, amount], total_label, total, note}, apart from the net
// and from what is paid out with the run (T-0280)}. An overtime row may have a fourth item, {title, steps, notes}: how it was
// calculated (T-0218). Each payslip starts a new page.
#let rtl-text = sys.inputs.lang == "ar"

#set document(title: sys.inputs.title)
#set page(
  paper: "a4",
  margin: (x: 1.8cm, top: 1.8cm, bottom: 2cm),
  header: if sys.inputs.draft != "" {
    align(center, text(size: 8.5pt, fill: luma(70), sys.inputs.draft))
  },
)
#set text(
  // The bundled faces (documents::FONT_FAMILIES): Arabic first, Latin for the rest.
  font: ("noto naskh arabic", "open sans"),
  size: 10.5pt,
  lang: sys.inputs.lang,
  dir: if rtl-text { rtl } else { ltr },
)
#set par(leading: 0.7em, spacing: 0.9em)

// How an overtime line was calculated, across the whole table under that line. Never cut by a page end.
#let explained(x) = table.cell(colspan: 3, breakable: false, align: start, inset: (x: 12pt, y: 5pt))[
  #set text(size: 8.5pt, fill: luma(70))
  #set par(leading: 0.55em, spacing: 0.6em)
  #if x.title != "" { par(x.title) }
  #if x.steps.len() > 0 { enum(..x.steps.map(step => [#step])) }
  #for note in x.notes { par(note) }
]

#let payslip(d) = [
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
        ..section.rows.map(r => (
          r.at(0), text(fill: luma(90), r.at(1)), r.at(2),
          ..if r.len() > 3 { (explained(r.at(3)),) },
        )).flatten(),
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
    #if "earlier" in d {
      line(length: 100%, stroke: 0.3pt)
      grid(
        columns: (1fr, auto),
        row-gutter: 0.8em,
        ..d.earlier.rows.map(r => (r.at(0), [#r.at(1) #d.currency])).flatten(),
        text(size: 13pt, d.earlier.total_label),
        text(size: 13pt)[#d.earlier.total #d.currency],
      )
    }
  ]

  #if "outside" in d {
    block(above: 1em, width: 100%, breakable: false, inset: 8pt, stroke: (paint: luma(150), thickness: 0.5pt, dash: "dashed"))[
      #text(size: 10.5pt, d.outside.title)
      #grid(
        columns: (1fr, auto),
        row-gutter: 0.7em,
        ..d.outside.rows.map(r => (r.at(0), [#r.at(1) #d.currency])).flatten(),
        ..if d.outside.rows.len() > 1 { (d.outside.total_label, [#d.outside.total #d.currency]) },
      )
      #text(size: 9pt, fill: luma(70), d.outside.note)
    ]
  }

  #if d.notes.len() > 0 {
    v(0.6em)
    for note in d.notes {
      par(text(size: 9pt, fill: luma(70), note))
    }
  }

  #place(bottom + start, text(size: 8.5pt, fill: luma(90), d.footer))
]

#for (index, slip) in sys.inputs.slips.enumerate() {
  if index > 0 { pagebreak() }
  payslip(slip)
}
