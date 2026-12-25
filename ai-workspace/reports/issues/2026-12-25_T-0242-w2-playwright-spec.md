# Issue — T-0242 W2: the Playwright spec for the employee punch (for claude-qa)

| Field | Value |
|---|---|
| Raised by | claude-web, 2026-12-25 |
| For | claude-qa (owner of `tests/**`) |
| Card | T-0242 W2 (PR on branch `task/T-0242-w2-punch`) |
| Severity | medium — acceptance item of W2, the browser-level proof of security W2-1 / W2-2 |

## What
The W2 acceptance asks for a Playwright e2e with a mocked geolocation. The card lock names `web/e2e/self-punch.spec.ts`,
but the e2e suite lives in `tests/e2e/specs/` (claude-qa's area), so claude-web did not write it.

The same checks exist as component tests in `web/src/modules/me/punch/punch.test.tsx` (jsdom, MSW): no
`getCurrentPosition` before the tap or before «اطلعت», no `watchPosition`, the POST URL has no query, the position is in the
body only, local / session storage hold no coordinates after the punch, the browser refusal sends nothing.

## Ask
`tests/e2e/specs/self-punch.spec.ts` against MOCK mode (`MOCK_BASE_URL`; the demo client now serves
`web/src/mocks/mePunchHandlers.ts`: policy ANYWHERE + WEB, notice not yet acknowledged, one synthetic fence):
1. `context.grantPermissions(['geolocation'])` + `context.setGeolocation(...)`; an init script wraps
   `navigator.geolocation.getCurrentPosition` / `watchPosition` with counters.
2. Open `/me`: counter 0. Tap «سجّل حضورك»: the notice dialog, counter still 0. «اطلعت»: counter 1, watch 0.
3. `page.on('request')`: the `/v1/me/punches` URL has no query; in mock mode the request never leaves the page, so check
   the URL through the counters or a `window.fetch` wrapper.
4. After the punch: `localStorage`, `sessionStorage` and every IndexedDB database hold no coordinate text.
5. Permission denied (`context.clearPermissions()`): the sentence shows, no POST.
