# 2027-01-02 claude-web: the attendance sheet of a settlement (T-0326)

- Done: the second exit (go on without the days, with the tick for overtime), what the settlement is without on its card and on the sheet page, the receipt names overtime that no amount pays, who asked (the system, after whose change), planned and worked time, totals, waiting requests and changed days of closed months on the sheet page, the list page `/eos/settlement-sheets` with search, state, filters, the text of the setting.
- Way in: buttons on the settlements page and on the monthly attendance sheet. The menu is unchanged.
- Left: overtime as time off and leave settlements are not in the contract; the activity log is the history on the sheet page.
- HANDOFF: draft PR on top of `task/T-0326-settlement-sheet-server`. Written against mocks that follow the contract; no real server, no browser. Somebody the sheet was handed to, without the right to confirm sheets, cannot open the list (the server answers 403), only the sheet itself.
