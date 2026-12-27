# files (layer 1, platform)

One uploaded file, end to end (card T-0111 part F1, migration 0040). The module that owns a record decides who may
attach, open or remove its files; this crate does everything else.

## Life of a file

| Step | What happens | Status |
|---|---|---|
| `POST /v1/files` | name, type, size and SHA-256 are declared and checked; no byte is sent before | `AWAITING_UPLOAD` |
| `PUT /v1/files/{file_id}/content` | size, SHA-256 and the real type are checked on the bytes, then encrypted and stored | `QUARANTINED` |
| job `files.file.scan` | the scanner decides | `CLEAN`, `INFECTED` or `SCAN_FAILED` |
| `POST /v1/files/{file_id}/check` | a file that could not be checked goes through the scanner again (right of attaching); never a harmful one | `SCAN_FAILED` → `QUARANTINED` |
| `POST /v1/files/{file_id}/links`, `GET /v1/files/links/{token}` | a link for this person and this file, 60 seconds | only `CLEAN` |
| `DELETE /v1/files/{file_id}` | gone from every answer at once | `REMOVED` |
| job `files.file.sweep` | the bytes are deleted when no retention date and no legal hold keeps them | row stays |

Limits: PDF, JPEG, PNG; 1 byte to 10 MiB; 10 files per record; 8 transfers at a time per process. An upload that
never arrives is closed after 24 hours.

## A file before its record (T-0208)

A request that needs a paper cannot be sent without it, so the paper comes first: `owner_type` `unsent` (`files::UNSENT`)
with a random `owner_id` of the screen's choice, one per field. It goes through the same steps. Only the person who sent
it sees it, and only a holder of one of the rights in `Owners::with_unsent` may send one; at most 30 wait per person.
The module that creates the record calls `lifecycle::set_of_record` in the same transaction: the file moves to the record
once (the trigger of migration 0050 allows nothing else) and from then on the module decides. A file nobody took is
removed, bytes and all, 24 hours after it was registered, by the sweep job queued at that moment.

## A file the server made (T-0244 S4)
`store_generated` keeps bytes the server rendered itself (payslip PDFs): same table, same encryption and storage, same owner check
and short-lived links; checked against the accepted types like an upload, never scanned (they never came from outside): CLEAN at
once with scanner `generated`. The owning module records the file in the transaction returned and removes it when its time is over
(`lifecycle::remove_of_record`); a file no record took is closed by the sweep a day later, bytes included.

## Why the bytes pass through the API

The storage library can make presigned addresses, so a browser could talk to storage directly. We do not use them:
every file is encrypted with the company's own key (T-0109, `secrets::Keyring`) before it leaves the API, and a browser
could do that only if it were given the key. The price is API memory and time, which the limits above bound. It also
means that no address of the storage is ever public, and that every opening is checked and audited.

## Use it from another module

1. Implement `files::FileOwner` in the api's wiring (or in the module) and register it in `api::file_owners()`.
   No owner registered for a type = every access refused. `FORBIDDEN` on an existing file is answered as 404.
   A record that takes no change answers `CONFLICT` with a detail code (payroll: `RUN_NOT_OPEN`); the screen's
   sentence hangs on that code (`web/src/components/attachments/fileRules.ts`).
   The owner is asked before the bytes are sent and again before they count. An owner that locks its own record
   for a change does so in `authorize`, and before it calls `lifecycle` (one lock order).
   `FileAction::CheckAgain` (repeat a failed check) is asked for separately from attaching.
2. A form that sends files with a new record: `files::lifecycle::set_of_record` (see above). It returns the files that
   cannot go; refuse the request then, and the transaction leaves them where they were.
3. When the record is deleted: `files::lifecycle::remove_of_record` in the same transaction.
   When the papers change hands (T-0264: a new hire's paper becomes a paper of his employee file):
   `files::lifecycle::move_of_record`; usable files move, links end, each move audited (`files.file.attach`).
   For a list that shows which records have files: `lifecycle::count_of_records` (usable and unusable files apart).
4. Retention and hold: `lifecycle::set_retention`, `lifecycle::set_legal_hold`. The period is not decided (counsel).

## Settings (api and worker, `.env.example`)

`FILES_S3_*` and `FILES_SCANNER`; empty = not set. Storage, scanner and `SECRETS_KEK` are all needed; otherwise the
file endpoints answer 503, the jobs wait, and everything else works. Plain http is accepted for loopback only. With
`FILES_S3_ENDPOINT` the address is path-style and needs a key pair; without it AWS is used with the service's role.

## Scanner

`Scanner` is a small port. `test` is the only implementation: it approves the three invented samples in `src/scan.rs`,
reports the anti-virus test marker as harmful and leaves anything else closed (`SCAN_FAILED`). Both processes refuse to
start with it outside `APP_ENV` local or test. The real scanner is the Owner's decision.

## Rules

- Logs and audit hold ids, codes and sizes; never a file name, a hash, a token or content. The API gives the hash
  only to the person who registered the file, and only until its bytes arrive.
- No database connection is held while storage or the scanner works. `Keyring::seal_field` locks the company's key row
  until the commit, so the encryption has its own short transaction.
- Bytes are never in PostgreSQL. The object key is `<tenant_id>/<file_id>`, derived, never stored.

Tests: `cargo test -p files` (unit tests need nothing; `tests/files_db.rs` needs the dev PostgreSQL). Storage in tests is
in memory; nothing needs a cloud account.

## Open points

- TLS to the storage uses `rustls` on `ring`, as the rest of the backend does. `rustls` 0.23.48 marks that provider as
  deprecated because it has no post-quantum key exchange. The successor, `aws-lc-rs`, is a second crypto library with a C
  toolchain: a decision for the whole backend, not for this crate.
- A scan job that dies in the middle leaves the file `QUARANTINED`; it can be removed and sent again.
