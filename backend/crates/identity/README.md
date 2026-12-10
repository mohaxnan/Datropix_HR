# identity — layer 1: users, credentials, sessions, MFA, SSO links

Purpose (architecture/module-boundaries.md): `authenticate()`, `current_user()`. Built by card T-0093.

Empty on purpose: card T-0092 registered the crate in the workspace (`backend/Cargo.toml`) so T-0093 needs no
lock on that hot spot. T-0093 adds the session middleware that inserts the `access::Principal` the api's
`Authenticated` extractor reads.

Must NOT go here: HR data about the person (employees live in `people`), tenant data outside RLS.
