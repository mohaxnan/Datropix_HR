# Issue — end app sessions on every Keycloak password change (T-0104 finding → claude-backend)

**Raised by:** claude-security (T-0104)   **For:** claude-backend (auth/BFF, ADR-0017 D2.11)   **Severity:** medium

Verified on Keycloak 26.8.2: the password-reset form has a "sign out other sessions" box that the user can untick.
With it off, Keycloak keeps the other sessions and sends **no** back-channel logout, so our app sessions survive a
password reset. Back-channel logout alone is therefore not enough.

Asked: when the event feed (`datropix-events-reader`) reports `UPDATE_PASSWORD` or `UPDATE_CREDENTIAL` for a
user, end all of that user's app sessions except the one that made the change (if any). Test with the T-0104
stack (`tests/keycloak-config`).
