// The bench measures a limited endpoint within the api's own limit (T-0292).
//   node --test .github/scripts/api-bench.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { ENDPOINTS, LIMITS, run } from './api-bench.mjs';

const PDF = '/v1/letters/{letter}/pdf';
const REFILL_MS = 300; // the stub's "minute"

test('the limit equals the constant in the api, and every limited path is a measured one', () => {
  const source = readFileSync(new URL('../../backend/bins/api/src/routes/letters.rs', import.meta.url), 'utf8');
  const limit = Number(/pub const PDF_REQUESTS_PER_MINUTE: u32 = (\d+);/.exec(source)?.[1]);
  assert.equal(LIMITS.get(PDF), limit);
  for (const path of LIMITS.keys()) assert.ok(ENDPOINTS.some(([, p]) => p === path), path);
});

// A stub api: one ISSUED letter, and the PDF route with the api's limiter (a full budget that refills evenly).
async function withStub(refillMs, use) {
  const limit = LIMITS.get(PDF);
  const seen = { pdf: 0, refused: 0 };
  let budget = limit;
  let last = performance.now();
  const server = createServer((request, response) => {
    let status = 200;
    if (request.url.endsWith('/pdf') && request.url.startsWith('/v1/letters/')) {
      const now = performance.now();
      budget = Math.min(limit, budget + ((now - last) * limit) / refillMs);
      last = now;
      seen.pdf += 1;
      if (budget >= 1) budget -= 1; else { status = 429; seen.refused += 1; }
    }
    response.writeHead(status, { 'content-type': 'application/json' });
    response.end(JSON.stringify(request.url === '/v1/letters' ? { items: [{ id: 'l1', status: 'ISSUED' }] } : {}));
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  try {
    return await use(`http://127.0.0.1:${server.address().port}`, seen);
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

const options = (base, limitPauseMs) => ({
  base, tokens: { admin: 'a', employee: 'e' }, origin: 'http://localhost', runs: 50, label: 'test', limitPauseMs,
});

test('50 measured calls of the letter PDF, none refused, the pause is not part of a number', async () => {
  await withStub(REFILL_MS, async (base, seen) => {
    const report = await run(options(base, REFILL_MS + 50));
    const pdf = report.results.find((r) => r.name === `GET ${PDF}`);
    assert.equal(pdf.n, 50);
    assert.ok(pdf.max < REFILL_MS, `max ${pdf.max} ms`);
    assert.deepEqual(seen, { pdf: 3 + 27 + 3 + 23, refused: 0 });
  });
});

test('a refused call still fails the bench: it never becomes a number', async () => {
  await withStub(60_000, async (base) => {
    await assert.rejects(run(options(base, 0)), /letters\/\{letter\}\/pdf: HTTP 429/);
  });
});
