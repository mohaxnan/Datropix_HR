# Issue Report
Filed By:  claude-web
Date:      2026-12-30
Severity:  P2 (the one list for the payroll settings; nothing here stops today's pages)
Phase:     Phase 4
Related:   T-0280 S1 to S5, T-0250, T-0251, T-0279 S4 / S5, T-0270, T-0278 S5; `2026-12-30_pay-group-settings-server-parts.md` (details of B)
Status:    OPEN. Server rows for claude-backend / claude-orch; web rows for claude-web

## How to read it
Every page, tab, card, column, field, option and button of the approved payroll settings, one line each.
- **HAVE**: on the page and it really works (also what `task/T-0280-s2-pay-items-web` adds).
- **WEB**: the server can do it, the page is missing.
- **SERVER**: no route, field or value carries it. The page does not show it, so there is no dead control.
- **UNSEEN**: the design source shows no picture of it. Not built, and not said to be absent.

## A. Settings home and menu
| # | Element | State |
|---|---|---|
| A1 | Menu at the side on the home and on every payroll settings page | HAVE |
| A2 | Way back, title, search field with its hint text | HAVE |
| A3 | Search finds pages, lists and single settings by name and by everyday words | HAVE (the search of the old home, now in the menu) |
| A4 | Quick access as the first entry; its page is a set of cards with a title and one line each | HAVE (every card of the old home) |
| A5 | Group "basics": company, employees, requests and tasks, access | HAVE (each opens today's page; no list of sub-pages under them) |
| A6 | Group "human resources": attendance, leave, payroll | HAVE |
| A7 | Payroll opened out, its entries indented, the open one marked | HAVE |
| A8 | Entry 1 pay groups | HAVE |
| A9 | Entry 2 electronic payment | UNSEEN inside, SERVER too (no bank connection). Left out |
| A10 | Entry 3 pay components | HAVE |
| A11 | Entry 4 leave settlement and end of service | HAVE |
| A12 | Entry 5 pay rules that depend on attendance | HAVE |
| A13 | Groups for recruitment, performance, expenses, travel, subscriptions, programming access | no such module of ours: not shown |
| A14 | The same menu beside the other settings pages (general, attendance, leave, security, alerts) | HAVE since #985: menu and way back only, the content of those pages is unchanged |

## B. Pay groups
| # | Element | State |
|---|---|---|
| B1 | Card per group: name, number of people, settings button | HAVE |
| B1a | Look of the card of a group that is switched off | UNSEEN. Ours: the same card with the label "off" |
| B2 | Card: currency | SERVER |
| B3 | Group page with four parts | HAVE |
| B4 | Name of the group, change it | HAVE |
| B5 | Cut-off day, pay day | SERVER (T-0250 S2) |
| B6 | Pay currency card | SERVER |
| B7 | Attendance sheet switch per group | SERVER (one setting for the company, shown and linked) |
| B8 | Payslip sharing: switch, days after the pay day, by e-mail | SERVER |
| B9 | Salary days: calendar days, or always 30 | SERVER (page is there, the server offers 30 only) |
| B9a | Inside "always 30": a choice of the fixed number of days | SERVER, no field for it. The design source shows one value, 30 |
| B10 | People: search, filter, add several, remove, who cannot be added | HAVE; the list is that of the latest calculated run: SERVER for a members list |
| B11 | Approval chain of a group: switch, ordered people, add, remove, order | WEB: the server part came with #984 |
| B12 | People responsible with a role each, add, remove, explanation of the roles | WEB: the server part came with #984 |
| B13 | Six links to the kinds of amounts | four HAVE; allowances and loans are WEB now that both tabs exist (`GroupCalc.tsx`) |
| B14 | Creating a group in three steps | T-0278 S5; third step WEB (server part with #984) and UNSEEN |
| B14a | Step 1: name | WEB in the steps; the server has it |
| B14b | Step 1: currency (required) | SERVER (as B6) |
| B14c | Step 1: current pay period, read only | WEB |
| B14d | Step 1: cut-off day (required); pay day (required, only after the cut-off day) | SERVER (as B5) |
| B14e | Step 1: is attendance needed for this group, switch | SERVER (as B7) |
| B14f | Step 2: choose employees, at least one; number and first ones shown | WEB in the steps; placing works on the group page (B10) |
| B14g | Step 3: people responsible, each with a role, add and remove | WEB (server part with #984); UNSEEN |
| B14h | Line of the three steps, back, next, a message at each empty required field | WEB |

## C. Pay components: what all tabs share
| # | Element | State |
|---|---|---|
| C1 | Path, title, tabs in order: allowances, loans, variable pay, deductions, other expenses | four HAVE; other expenses SERVER (G) |
| C2 | Name in two languages, state, description, actions at the end of the row | HAVE |
| C3 | Column "worked out from" | HAVE, in words, read only |
| C4 | State shown as a label, on or off | HAVE |
| C5 | Pay group picker over variable pay and deductions | SERVER: both hold for all groups, the page says so (T-0251 S2) |
| C6 | Loading, empty, failed, no right | HAVE |

## D. Allowances
| # | Element | State |
|---|---|---|
| D1 | Card "salary and fixed allowances" with its columns | HAVE |
| D2 | Basic salary, locked, no actions | HAVE |
| D3 | Housing allowance, other allowances of the contract | HAVE, read only: they are changed in the contract |
| D4 | Transport and commission as fixed items of the company | HAVE since T-0280 S2 (web): transport and commission are ready allowances; the amount is written per employee |
| D5 | Switch per fixed allowance | HAVE: asks first and says who keeps the allowance. Refused while a run that was not sent pays it; the months are named |
| D6 | Edit a fixed allowance: name, description, way of working out | HAVE for the names and the description. The way of working out is shown, not changed (T-0251 S5) |
| D7 | Card "remaining allowances": list of the company's allowances | HAVE: the company's list, with the number of employees |
| D8 | Button "add allowance" and its form | HAVE: names in Arabic and English, description. The form of the reference is still UNSEEN; ours asks what the server keeps |
| D9 | Allowance worked out by a formula (a share of the basic salary) | SERVER (T-0251 S5): formulas are not built, no control is shown |

## E. Loans
| # | Element | State |
|---|---|---|
| E1 | Card with title and one line | HAVE |
| E2 | Policy: highest loan as a number of monthly salaries, none or 1 to 24 | HAVE; new on the page, the server had it |
| E3 | Policy: the salary it is measured on, full or basic | SERVER: always the full contract wage, said beside the field |
| E4 | Policy: more than one open loan at the same time | HAVE; new on the page |
| E5 | Ours besides: smallest and largest amount, months of repayment, months of service, share of the wage without consent, probation, postponements a year, salary advance on or off | HAVE; new on the page, no screen had them |
| E6 | Table of loan types: name, state, description | SERVER (T-0279 S4). Today two fixed kinds, loan and salary advance: shown as such |
| E7 | Switch, edit, delete per type | the switch of the salary advance is HAVE; the rest SERVER |
| E8 | Button "add loan" and its page: two names (required), description, where the money is paid, which way is the default | SERVER (T-0279 S4, S5) |

## F. Variable pay and deductions
| # | Element | State |
|---|---|---|
| F1 | Card "from attendance", variable pay: overtime, worked out from, description | HAVE. The share over the hourly wage is that of the employee's overtime policy, 50% at least; hours come in by themselves from the confirmed sheet only |
| F2 | Overtime: edit | HAVE as a link to the hours of the overtime rate; its own formula SERVER |
| F3 | Overtime: switch | SERVER (overtime is paid when it is approved) |
| F4 | Card "variable additions": name, state, description | HAVE, with a description per item, ready or own |
| F5 | Button "add" for an addition or a deduction | HAVE: before the first entry; a new deduction states its legal basis. The form of the reference is UNSEEN |
| F6 | Switch per name (stop, use again) | HAVE, for the ready names too; refused while a run that was not sent has an amount of it |
| F7 | Edit a name in both languages | HAVE for the names of the company; the names of the ready ones are the same in every company |
| F8 | Description of a name | HAVE |
| F9 | Delete a name | HAVE while nothing ever used it; used, ready and joined names are switched off or stay |
| F10 | Ours besides: join two names, number of entries, last month, what allows a deduction | HAVE |
| F11 | Switch on the ready names | HAVE |
| F12 | Card "from attendance", deductions: seven kinds with state, worked out from, description | HAVE |
| F13 | Lateness, early leave, short hours: switch | HAVE, for the whole company, with the check of the legal basis first |
| F14 | Missing punch: switch | SERVER: it never takes money, whatever is chosen; shown as off |
| F15 | Absence, unpaid leave, sick leave, violations: switch | SERVER; shown as they are. Absence and lateness follow the source of attendance |
| F16 | Edit a deduction from attendance: description, formula | SERVER (T-0251 S2, S5). The pencil opens today's setting where there is one |
| F17 | Formula editor: variables with search, operators, remove, final sentence, error text | SERVER (T-0251 S5, T-0280 S3) |
| F18 | Social insurance among the deductions | HAVE: a card with the rates of each scheme. A new rate version: HAVE since #985, for `payroll.component.manage` |
| F19 | Extra duty and other company additions as columns of the run | HAVE since T-0278 S8 |

## G. Other expenses
| # | Element | State |
|---|---|---|
| G1 | Card for flight tickets with a button to its policy | SERVER, no card yet; the policy page is UNSEEN |
| G2 | Card for business trips with a button to its policy | SERVER (T-0270); the policy page is UNSEEN |
The tab is left out until one of the two exists.

## H. Leave settlement and end of service
| # | Element | State |
|---|---|---|
| H1 | Two tabs | HAVE |
| H2 | Switch: the attendance sheet has to be approved before a final settlement | SERVER |
| H3 | Pay group picker | SERVER (rules per company) |
| H4 | Base of the end-of-service award | shown: HAVE; changing it: `POST /v1/eos/rules` is there, held back until the server has the legal floor (T-0280 S4) |
| H5 | Base of the leave balance | the same |
| H6 | Base of the Art. 77 compensation | SERVER |
| H7 | Save per card, open only after a change; final sentence that opens | with H4 to H6 |
| H8 | Switch: the attendance sheet before a leave settlement | SERVER |
| H9 | Switch: fewest days of leave to ask for the pay ahead | SERVER; the number field is UNSEEN |
| H10 | Base of the leave pay: full, basic, basic and chosen allowances | as H4 |

## I. Pay rules that depend on attendance
| # | Element | State |
|---|---|---|
| I1 | Tab "hour rate": explanation | HAVE |
| I1a | Example of the hour rate | HAVE, ours: one employee, two overtime hours, the amount for each choice of the hours of a day |
| I2 | Table of hour policies: name, hours, people, default label, edit, delete | SERVER (T-0280 S5). Today one rule for the company: HAVE |
| I3 | Button and drawer "add hour rate": name, hours a day, default | SERVER; the adding form is UNSEEN |
| I4 | Tab "exempt from deductions" | UNSEEN; SERVER for a list (T-0251 S4) |
| I5 | Ours besides: reminder to confirm the receipt, exemption from paying through a bank | HAVE |

## Server parts, in the order that opens most
1. Pay items of the company as data: allowances, additions and deductions with two names, description, state, way of working out; add, edit, on / off, delete while unused (D4 to D9, F4, F5, F8, F9, F11).
2. Attendance rules per pay group, and a switch for each kind (C5, F3, F14, F15; T-0251 S2).
3. Loan types with the way of paying out, and the wage the cap is measured on (E3, E6 to E8; T-0279 S4, S5).
4. Formulas (D9, F2, F16, F17; T-0251 S5).
5. Group fields: currency, cut-off and pay day, sheet switch, payslip sharing, second day basis, members list (B2, B5 to B10).
6. End of service: legal floor, base per group, Art. 77, sheet conditions, fewest days (H2 to H10).
7. Hour policies and the list of exempt people (I2 to I4).
8. Policies for trips and tickets (G1, G2).
9. A version on `PATCH /v1/tenancy/settings` and on names: of two people who save the same thing, the last one wins. The loan policy reads again before it saves and stops when it finds a
   change; between that read and the save there is still a moment.
