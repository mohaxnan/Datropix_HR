#!/usr/bin/env node
// Read-endpoint latency of the api against the seeded demo company (T-0155). Used by .github/workflows/perf.yml.
// Report only: nothing here fails on a slow number. Synthetic data only; the session tokens are throwaway rows
// written into a CI-only database (never a real sign-in, never a secret).
//
//   node api-bench.mjs prepare --base URL --tokens tokens.json --origin http://localhost:5180
//        makes sure one HR letter is ISSUED (the seeds create none): requests it as employee.demo and approves
//        every open step with the demo users until the worker has rendered it.
//   node api-bench.mjs run --base URL --tokens tokens.json --runs 50 --label release --out release.json
//        3 warm-up calls, then <runs> sequential calls per endpoint; wall time incl. the whole body. An endpoint with a
//        request limit (LIMITS) gets the same calls in rounds within the limit, with an unmeasured pause between them.
//   node api-bench.mjs compare --before debug.json --after release.json   → Markdown (job summary)
//
// tokens.json: { "admin": "<43-char token>", "employee": "…", "hr": "…", "payroll": "…", "manager": "…" }
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';

const SESSION_COOKIE = '__Host-datropix_session';
const CSRF_LABEL = 'datropix-csrf-v1:'; // identity::crypto::csrf_token_for

export const ENDPOINTS = [
  // [role, path]; {name} = a value found by discover(); a path with an unknown value is reported as skipped.
  ['admin', '/v1/auth/session'],
  ['admin', '/v1/tenancy/company-profile'],
  ['admin', '/v1/tenancy/legal-entities'],
  ['admin', '/v1/tenancy/legal-entities/{legal_entity}'],
  ['admin', '/v1/tenancy/settings'],
  ['admin', '/v1/tenancy/feature-flags'],
  ['admin', '/v1/access/permissions'],
  ['admin', '/v1/access/roles'],
  ['admin', '/v1/access/users'],
  ['admin', '/v1/audit/events'],
  ['admin', '/v1/people/employees'],
  ['admin', '/v1/people/employees/{employee}'],
  ['admin', '/v1/people/employees/{employee}/contracts'],
  ['admin', '/v1/people/employees/{employee}/documents'],
  ['admin', '/v1/people/employees/{employee}/events'],
  ['admin', '/v1/people/org-units'],
  ['admin', '/v1/people/positions'],
  ['admin', '/v1/people/documents/expiring'],
  ['admin', '/v1/approvals/inbox'],
  ['admin', '/v1/approvals/history'],
  ['admin', '/v1/approvals/requests'],
  ['admin', '/v1/approvals/request-types'],
  ['admin', '/v1/approvals/delegations'],
  ['admin', '/v1/leave/types'],
  ['admin', '/v1/leave/holidays?year={year}'],
  ['admin', '/v1/leave/requests'],
  ['admin', '/v1/leave/employees/{employee}/balances'],
  ['employee', '/v1/leave/me'],
  ['admin', '/v1/time/attendance/summary?month={month}'],
  ['admin', '/v1/time/employees/{employee}/attendance?from={from}&to={to}'],
  ['admin', '/v1/time/punches?employee_id={employee}&from={from}&to={to}'],
  ['admin', '/v1/time/corrections'],
  ['admin', '/v1/time/shifts'],
  ['admin', '/v1/time/shift-assignments'],
  ['admin', '/v1/today/summary'],
  ['admin', '/v1/today/documents'],
  ['admin', '/v1/today/contracts'],
  ['admin', '/v1/today/absences'],
  ['admin', '/v1/today/people-events'],
  ['admin', '/v1/today/headcount'],
  ['admin', '/v1/today/alerts'],
  ['admin', '/v1/me/notifications'],
  ['admin', '/v1/me/notifications/unread-count'],
  ['admin', '/v1/alerts/settings'],
  ['admin', '/v1/payroll/runs'],
  ['admin', '/v1/payroll/runs/{run_locked}'],
  ['admin', '/v1/payroll/runs/{run_locked}/entries'],
  ['admin', '/v1/payroll/runs/{run_locked}/payslips'],
  ['admin', '/v1/payroll/runs/{run_locked}/payslips/{payslip_employee}'],
  ['admin', '/v1/payroll/runs/{run_locked}/payslips/{payslip_employee}/pdf'],
  ['admin', '/v1/payroll/gosi-rates'],
  ['admin', '/v1/payroll/employees/{employee}/pay'],
  ['admin', '/v1/eos/rules'],
  ['admin', '/v1/eos/settlements'],
  ['admin', '/v1/eos/settlements/{settlement}'],
  ['admin', '/v1/eos/settlements/{settlement}/document'],
  ['admin', '/v1/loans'],
  ['admin', '/v1/loans/{loan}'],
  ['admin', '/v1/custody/assets'],
  ['admin', '/v1/custody/assignments'],
  ['admin', '/v1/custody/employees/{employee}/clearance'],
  ['admin', '/v1/discipline/violation-types'],
  ['admin', '/v1/discipline/violations'],
  ['admin', '/v1/letters'],
  ['admin', '/v1/letters/templates'],
  ['admin', '/v1/letters/{letter}'],
  ['admin', '/v1/letters/{letter}/pdf'],
  ['admin', '/v1/me/summary'],
  ['employee', '/v1/me/summary'],
  ['employee', '/v1/me/payslips'],
  ['employee', '/v1/me/payslips/{my_run}'],
  ['employee', '/v1/me/payslips/{my_run}/pdf'],
  ['employee', '/v1/me/violations'],
  ['admin', '/v1/reports'],
  ['admin', '/v1/reports/attendance'],
  ['admin', '/v1/reports/discipline'],
  ['admin', '/v1/reports/eos-liability'],
  ['admin', '/v1/reports/eos-liability/xlsx'],
  ['admin', '/v1/reports/expiring-documents'],
  ['admin', '/v1/reports/headcount'],
  ['admin', '/v1/reports/leave'],
  ['admin', '/v1/reports/leave/xlsx'],
  ['admin', '/v1/reports/loans'],
  ['admin', '/v1/reports/payroll?run_id={run_locked}'],
  ['admin', '/v1/reports/payroll/xlsx?run_id={run_locked}'],
];

// Endpoints with a request limit of our own api: calls per minute and member (T-0292). api-bench.test.mjs compares the
// number with the api's source, so a changed limit cannot go unnoticed.
export const LIMITS = new Map([
  ['/v1/letters/{letter}/pdf', 30], // PDF_REQUESTS_PER_MINUTE, backend/bins/api/src/routes/letters.rs
]);
const WARM_UP = 3;
const LIMIT_PAUSE_MS = 61_000; // the whole budget is back after one minute

const csrfFor = (token) => createHash('sha256').update(CSRF_LABEL + token).digest('base64url');
const items = (body) => (Array.isArray(body) ? body : Array.isArray(body?.items) ? body.items : []);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function client(base, tokens, origin) {
  const call = async (role, method, path, body) => {
    const token = tokens[role];
    if (!token) throw new Error(`no session token for ${role}`);
    const headers = { cookie: `${SESSION_COOKIE}=${token}`, accept: 'application/json, application/pdf, */*' };
    if (method !== 'GET') {
      headers['x-csrf-token'] = csrfFor(token);
      headers.origin = origin;
      headers['content-type'] = 'application/json';
    }
    const response = await fetch(base + path, { method, headers, body: body ? JSON.stringify(body) : undefined });
    const bytes = new Uint8Array(await response.arrayBuffer());
    let json = null;
    if ((response.headers.get('content-type') || '').includes('json')) {
      try { json = JSON.parse(new TextDecoder().decode(bytes)); } catch { json = null; }
    }
    return { status: response.status, bytes: bytes.length, json };
  };
  return { call, get: (role, path) => call(role, 'GET', path) };
}

function monthBefore(date) {
  const d = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() - 1, 1));
  const last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0));
  const iso = (x) => x.toISOString().slice(0, 10);
  return { month: iso(d).slice(0, 7), from: iso(d), to: iso(last) };
}

async function discover(api) {
  const first = async (role, path, pick = (list) => list[0]?.id) => {
    const r = await api.get(role, path);
    return r.status === 200 ? pick(items(r.json)) : undefined;
  };
  const v = { ...monthBefore(new Date()), year: String(new Date().getUTCFullYear()) };
  v.employee = await first('admin', '/v1/people/employees?limit=50');
  v.legal_entity = await first('admin', '/v1/tenancy/legal-entities');
  v.run_locked = await first('admin', '/v1/payroll/runs', (l) => l.find((r) => r.status === 'LOCKED')?.id);
  if (v.run_locked) {
    v.payslip_employee = await first('admin', `/v1/payroll/runs/${v.run_locked}/payslips`, (l) => l[0]?.employee_id);
  }
  v.my_run = await first('employee', '/v1/me/payslips', (l) => l[0]?.run_id);
  v.settlement = await first('admin', '/v1/eos/settlements');
  v.loan = await first('admin', '/v1/loans');
  v.letter = await first('admin', '/v1/letters', (l) => l.find((x) => x.status === 'ISSUED')?.id);
  return v;
}

function fill(path, values) {
  const missing = [];
  const out = path.replace(/\{(\w+)\}/g, (_, name) => {
    if (values[name] === undefined) missing.push(name);
    return encodeURIComponent(values[name] ?? '');
  });
  return { path: out, missing };
}

const quantile = (sorted, q) => sorted[Math.min(sorted.length - 1, Math.max(0, Math.ceil(q * sorted.length) - 1))];

export async function run({ base, tokens, origin, runs, label, limitPauseMs = LIMIT_PAUSE_MS }) {
  const api = client(base, tokens, origin);
  const values = await discover(api);
  const results = [];
  for (const [role, template] of ENDPOINTS) {
    const name = `${role === 'admin' ? '' : `${role}: `}GET ${template}`;
    const { path, missing } = fill(template, values);
    if (missing.length) { results.push({ name, skipped: `no ${missing.join(', ')} in the seeded data` }); continue; }
    const warmUp = async () => {
      let last;
      for (let i = 0; i < WARM_UP; i += 1) last = await api.get(role, path);
      return last;
    };
    const perRound = (LIMITS.get(template) ?? Infinity) - WARM_UP;
    const warm = await warmUp();
    if (warm.status < 200 || warm.status > 299) { results.push({ name, skipped: `HTTP ${warm.status}` }); continue; }
    const ms = [];
    for (let i = 0; i < runs; i += 1) {
      if (i > 0 && i % perRound === 0) {
        await sleep(limitPauseMs);
        await warmUp();
      }
      const start = performance.now();
      const r = await api.get(role, path);
      ms.push(performance.now() - start);
      if (r.status !== warm.status) throw new Error(`${name}: HTTP ${r.status} on call ${i + 1}`);
    }
    ms.sort((a, b) => a - b);
    results.push({ name, n: runs, limit: LIMITS.get(template), bytes: warm.bytes, median: quantile(ms, 0.5), p95: quantile(ms, 0.95), min: ms[0], max: ms.at(-1) });
  }
  return { label, base, runs, at: new Date().toISOString(), results };
}

async function prepare({ base, tokens, origin }) {
  const api = client(base, tokens, origin);
  const issued = async () => (await discover(api)).letter;
  if (await issued()) return 'an ISSUED letter already exists';
  const created = await api.call('employee', 'POST', '/v1/letters', { letter_type: 'SALARY_CERTIFICATE', language: 'AR' });
  if (created.status !== 201) throw new Error(`letter request: HTTP ${created.status} ${JSON.stringify(created.json)}`);
  const deciders = ['manager', 'hr', 'admin', 'payroll'].filter((role) => tokens[role]);
  for (let round = 0; round < 60; round += 1) {
    for (const role of deciders) {
      const inbox = await api.get(role, '/v1/approvals/inbox');
      for (const request of items(inbox.json)) {
        await api.call(role, 'POST', `/v1/approvals/requests/${request.id}/decision`, {
          decision: 'APPROVE', activation: request.activation, comment: null,
        });
      }
    }
    if (await issued()) return `letter ISSUED after ${round + 1} round(s)`;
    await sleep(2000);
  }
  throw new Error('the letter was not ISSUED within 2 minutes (is the worker running?)');
}

const fmt = (x) => (x === undefined ? '–' : x >= 100 ? x.toFixed(0) : x.toFixed(1));

function compare(before, after) {
  const index = new Map(after.results.map((r) => [r.name, r]));
  const rows = before.results.map((b) => ({ b, a: index.get(b.name) }));
  const measured = rows.filter(({ b, a }) => b.median !== undefined && a?.median !== undefined);
  measured.sort((x, y) => y.b.median - x.b.median);
  const total = (k, side) => measured.reduce((sum, r) => sum + r[side][k], 0);
  const lines = [];
  lines.push(`### API read latency, ${before.runs} sequential calls per endpoint (ms) — ${before.label} vs ${after.label}`);
  lines.push('');
  lines.push(`Seeded demo company (40 employees, synthetic), one api process, PostgreSQL 17.6 on the same runner. Sorted by ${before.label} median.`);
  lines.push('');
  lines.push(`| # | endpoint | ${before.label} median | ${before.label} p95 | ${after.label} median | ${after.label} p95 | speed-up (median) | bytes |`);
  lines.push('|---:|---|---:|---:|---:|---:|---:|---:|');
  measured.forEach(({ b, a }, i) => {
    lines.push(`| ${i + 1} | \`${b.name}\` | ${fmt(b.median)} | ${fmt(b.p95)} | ${fmt(a.median)} | ${fmt(a.p95)} | ${(b.median / a.median).toFixed(1)}× | ${a.bytes} |`);
  });
  lines.push('');
  lines.push(`Sum of medians: ${before.label} ${fmt(total('median', 'b'))} ms, ${after.label} ${fmt(total('median', 'a'))} ms over ${measured.length} endpoints.`);
  const limited = measured.filter(({ b }) => b.limit);
  if (limited.length) {
    lines.push('');
    for (const { b } of limited) lines.push(`\`${b.name}\` allows ${b.limit} calls a minute: measured in rounds within that limit, pauses not counted.`);
  }
  const skipped = rows.filter(({ b, a }) => b.skipped || a?.skipped);
  if (skipped.length) {
    lines.push('');
    lines.push('Not measured:');
    for (const { b, a } of skipped) lines.push(`- \`${b.name}\`: ${b.skipped ?? a?.skipped}`);
  }
  return lines.join('\n');
}

async function main() {
  const [command, ...rest] = process.argv.slice(2);
  const { values } = parseArgs({
    args: rest,
    options: {
      base: { type: 'string' }, tokens: { type: 'string' }, origin: { type: 'string', default: 'http://localhost:5180' },
      runs: { type: 'string', default: '50' }, label: { type: 'string', default: 'run' }, out: { type: 'string' },
      before: { type: 'string' }, after: { type: 'string' },
    },
  });
  const tokens = values.tokens ? JSON.parse(readFileSync(values.tokens, 'utf8')) : {};
  if (command === 'prepare') {
    console.log(await prepare({ ...values, tokens }));
  } else if (command === 'run') {
    const report = await run({ ...values, tokens, runs: Number(values.runs) });
    writeFileSync(values.out, JSON.stringify(report, null, 2));
    const done = report.results.filter((r) => r.median !== undefined).length;
    console.log(`${report.label}: ${done} endpoints measured, ${report.results.length - done} skipped`);
    for (const r of report.results) console.log(r.skipped ? `  skip ${r.name}: ${r.skipped}` : `  ${fmt(r.median).padStart(7)} ms  ${r.name}`);
  } else if (command === 'compare') {
    const read = (p) => JSON.parse(readFileSync(p, 'utf8'));
    console.log(compare(read(values.before), read(values.after)));
  } else {
    console.error('usage: api-bench.mjs prepare|run|compare …');
    process.exit(2);
  }
}

if (import.meta.url === `file://${process.argv[1]}` || process.argv[1]?.endsWith('api-bench.mjs')) {
  main().catch((error) => { console.error(error.message); process.exit(1); });
}
