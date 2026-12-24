# PRIVATE-REPO — where sensitive knowledge lives

This repository is **public**. Some project knowledge is not: Owner conversations, the pilot
company's details, the detailed connector design for third-party HR systems, legal questions,
and security reports with open findings. That material lives in a separate **private** repository:

- GitHub: `MOHAM-ALT/Datropix_HR-private` (private, access via the Owner; `mohaxnan` has write access)
- Local clone: `C:\dev\Datropix_HR-private`

The public repository itself is `mohaxnan/Datropix_HR` (owner account chosen in ADR-0015).

A reference written as `(private: Datropix_HR-private/<path>)` points to a file in that repository,
at the same relative path it would have here.

Jisr reference-capture persistent session how-to: private repo → knowledge/jisr/capture-runbook/SESSION-PERSISTENT.md

## Rules for every agent
1. Read private files from `C:\dev\Datropix_HR-private` when your card needs them.
2. **Never copy, quote or summarize private content into this public repository** — not in code,
   comments, commits, PR text, cards, notebooks or reports. Link to the private path instead.
3. Never name the pilot company, its people or its systems here. Say "the pilot company".
4. Third-party HR systems are described publicly only as official-Open-API integrations or
   migration sources. Anything else about them (access channels, observed internals, incidents,
   strategy) is private.
5. New sensitive material (Owner interviews, competitor notes, security findings that are still
   open) is written in the private repository from the start.
6. CI fails if a known private path appears in this tree (`.github/workflows/ci.yml`, job
   `private-paths`). If it fails, remove the file — do not weaken the check.
7. Unsure whether something is sensitive? Put it in the private repo and ask claude-security.
8. CI also compares file CONTENT against a hash list of private-repo files
   (`.github/scripts/private-content.sha256`, job `private-paths`). After the private repo gains or
   changes files, regenerate it with the command at the top of `.github/scripts/private-content.mjs`
   (claude-devops owns this; hashes only, never the files).
