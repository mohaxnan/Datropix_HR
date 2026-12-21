# Email templates — notification e-mails (T-0173 S0)

> Owner: claude-ux · Copy and rules: [../17-email-notifications.md](../17-email-notifications.md) · Engine: minijinja 3.1.0
> These files are the **source** of the closed text catalog. claude-backend copies them unchanged into
> `backend/crates/alerts/` (S1, its lock) and embeds them with `include_str!`. A text change starts here.

## What lives here (and what must not)
- minijinja templates: one subject, one plain-text body and one HTML body for every e-mail (notice, grouped
  notice, daily / weekly digest, test mail), and one text catalog per language.
- NOT here: Rust code, web i18n JSON (the screen copy is in the spec page), personal data, any value from a
  notification's `params` or entity (rule E1).

| File | What it renders |
|------|-----------------|
| `subject.txt.j2` | The `Subject` header: one line, the company name last after « · » |
| `body.txt.j2` | The `text/plain` part (always sent: accessibility and plain-text clients) |
| `body.html.j2` | The `text/html` part: `lang` + `dir` on `<html>`, `<body>` and every content cell; inline styles only; no images, no external fonts, no tracking (E11) |
| `ar/_strings.j2` · `en/_strings.j2` | The text catalog as macros (`subject`, `heading`, `intro`, `kind_one`, `kind_line`, `total_line`, footer lines) with the plural rules |

## The context (closed list — the renderer gets nothing else)
| Name | Type | Value |
|------|------|-------|
| `lang` | `"ar"` \| `"en"` | E4: the person's choice, else the company's `general.default_language` |
| `purpose` | `"NOTICE"` \| `"DIGEST"` \| `"TEST"` | outbox `purpose` |
| `period` | `"DAILY"` \| `"WEEKLY"` \| none | digest only |
| `mode` | `"INSTANT"` \| `"DAILY"` \| `"WEEKLY"` \| `"OFF"` | the person's mode; `OFF` → the footer explains why a mandatory kind still came |
| `kinds` | list of `{code, n}` | from `kind_counts`, in the E3 order (approvals first), `n ≥ 1`; empty for TEST |
| `total` | integer | sum of `n` (0 for TEST) |
| `company` | string | company display name (tenant text: escaped in HTML by auto-escape; control characters removed by Rust before rendering, so the subject stays one line) |
| `product` | string | `app.productName` (no literal product name in a template) |
| `link` | string | E6: `/open/notifications/<id>?company=<tenant>` when `kinds` = one kind with `n = 1`, else `/notifications?company=<tenant>`; TEST: the e-mail settings page `?company=<tenant>` |
| `prefs_link` | string | the person's e-mail choices page (S5) `?company=<tenant>` |
| `has_reply_to` | bool | the company saved a `reply_to` |

What the mail looks like by case:
- **One notice** (one kind, `n = 1`): subject = `kind_one`, heading = the same line, no list, button «فتح الإشعار».
- **Several of one kind**: subject and heading = `kind_line` («3 طلبات موافقة بانتظار قرارك»), no list.
- **Several kinds**: subject «إجراء مطلوب: 4 إشعارات جديدة» when an approval kind is in the list, else
  «4 إشعارات جديدة»; heading = total; a list with one `kind_line` per kind.
- **Digest**: subject «ملخصك اليومي / الأسبوعي: …», heading «ملخص إشعاراتك …», list of every kind. A digest with
  `total = 0` is **not sent** (the renderer is not called).
- **Test**: no list, no privacy line, no preferences link; footer says who asked for it.

## Rules for the renderer (claude-backend)
1. Auto-escape on for `body.html.j2` (minijinja turns it on by the `.html.j2` name; the test below proves it).
   `subject.txt.j2` and `body.txt.j2` are not escaped: lettre encodes the header and the text part.
2. Trim one trailing newline of the subject render; reject (test) any subject that holds `\r` or `\n`.
3. `Content-Language: ar` / `en` as `lang` (E11); `multipart/alternative`, text part first, HTML last.
4. Tests to keep in Rust (from the card's E1): every kind × ar / en × (one, several of one kind, several kinds,
   daily digest, weekly digest, test) × mode (`INSTANT`, `OFF`) with the counts 1, 2, 3, 10, 11, 99, 100, 102;
   no `{{`, `{%` or `#` left in the text parts; the company name `MARKER<Co & "Sons">` escaped in HTML; and marker
   strings put into the notification's params / entity / people's names never appear in any part.

## Checked by claude-ux (2026-12-21)
Rendered with the minijinja 3.1.0 Python binding (same engine as the Rust crate): 894 renders (the matrix above),
0 errors; Arabic plural forms checked for 1, 2, 3, 10, 11, 99, 100, 101, 102, 103, 111 (CLDR categories).
Not checked: how Gmail / Outlook / Apple Mail show the HTML (claude-qa on the demo with Mailpit and one real client).
