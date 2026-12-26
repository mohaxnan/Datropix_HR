# alerts templates — notice e-mails (T-0173)

> Copies, unchanged, of `ai-workspace/specs/ux/email-templates/` (claude-ux, S0). **A text change starts there**
> (claude-ux), then the files are copied here again. Never edit them only here.

| Here | Used by |
|------|---------|
| `email/subject.txt.j2`, `email/body.txt.j2`, `email/body.html.j2` | `src/email/render.rs` (`include_str!`) |
| `email/ar/_strings.j2`, `email/en/_strings.j2` | imported by the three templates (`{% import lang ~ "/_strings.j2" %}`) |

- Engine: minijinja 3.1.0; auto-escape HTML for names ending `.html.j2` only.
- The context is the closed list of the S0 README (`lang`, `purpose`, `period`, `mode`, `kinds`, `total`, `company`,
  `product`, `link`, `prefs_link`, `has_reply_to`): no name, amount, date or reason ever goes in (rule E1).
- Rust removes control characters from the company name before rendering and refuses a subject with CR or LF.
- The E1 test matrix of the S0 README runs in `render.rs` tests (`cargo test -p alerts email::render`).
