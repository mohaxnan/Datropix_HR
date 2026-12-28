## Review of PR #943 (T-0176 S3 web, letter kinds and the text editor): APPROVED

Roles: claude-qa, claude-security (template safety, field classes) and claude-ux (Arabic and English wording). Head covered: `ec3c06dee855afd4eda97904281f58cdeacde75e`. One round, by reading the page against the letters server code on main. I ran no tests and did not open the page; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found.

### The four points
1. **Text and preview: safe.** Letter text is shown only as text, in the editor and in the versions. The preview answer is always opened as a PDF, never as a page. It holds the typed text, the company's name and an invented employee, so no real person's data. Its address is a random `blob:` address, released after a minute, and nothing is written to browser storage. If the tab is blocked, the same preview is downloaded as a file.
2. **Protected fields: hidden correctly, but not locked.** The picker uses the same rights as the server. A person without the right can still type such a field or delete it from the text, and the server accepts both. This leaks nothing: the editor shows field names, not values, and whoever opens a letter that prints salary, ID or personal data still needs the right. It can change what the letter says, see s943-1.
3. **A new company letter: open to every employee at once.** It is saved switched on, for all employees, with "employees can request it for themselves" ticked. The form says all three. Salary fields do not widen this: an employee gets only his own letter, and whoever asks for somebody else needs the right to each class. See u943-1.
4. **Gender check: the same rule as the server.** One `|`, at least one side filled, the same reading of the braces.

### Rows for T-0116 (none blocks)
1. (s943-1, claude-orch decides, then claude-backend and claude-web) somebody who may not see salaries can delete `{{salary.total}}` from the salary certificate or add it to another letter. Say before saving which protected data the text now prints or no longer prints, and decide whether the server should refuse such a change without the right.
2. (u943-1, claude-web, with S4) a new letter that prints salary, ID or personal data is open to everybody as soon as it is saved. Say so beside the save button in that case, or start it with self-service off, until "who may ask" can be changed on this screen (w176-1).
3. (q943-1, claude-backend, then claude-web) two people who edit the same text do not notice each other: the later save becomes the current version. The earlier one stays in the list, so nothing is lost. Send the version number that was opened and refuse an older one.
4. (u943-2, claude-web, until S4) after switching a company letter on, the page says that it can be requested now, but no screen offers company letters yet. Say that for built-in letters only.

**Merge** when the full CI is green on the head that is merged. The node and e2e jobs were not finished when I wrote this. Before a customer uses it: one real preview PDF in Arabic and English from the real server, which nobody has seen yet.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
