import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler, getResponse } from 'msw';
import { ROLE_RIGHTS, groupIdOfRun, payGroupsOf } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';

/**
 * The payroll API as a payroll manager of pay groups sees it who has no payroll right in the company (T-0280 S1c): the
 * table of `backend/crates/payroll/src/group_rights.rs` and of the services that ask it. What is not in the table is
 * refused, as every service of the server that does not ask for a role.
 */

type Right = Schemas['GroupRight'];
type Role = Schemas['GroupRole'];
type Transfer = Schemas['PayrollTransfer'];

/** Of one run: method, what follows the run in the address, the right. */
const OF_RUN: ReadonlyArray<readonly [method: string, rest: RegExp, right: Right]> = [
  ['GET', /^$/, 'VIEW'],
  ['GET', /^\/(columns|comparison|entries|payslips|exclusions|attendance|sending-stops|mudad-check|summary|payments|payment-blocks|outside-payments|carried-salaries|reopened-payslips|activity|added-people|late-joiners|raises-without-past-pay)$/, 'VIEW'],
  ['GET', /^\/payslips\/[^/]+(\/pdf)?$/, 'VIEW'],
  ['POST', /^\/(payslips\/pdf|table\/xlsx)$/, 'VIEW'],
  ['POST', /^\/(calculate|review|attendance\/remind)$/, 'PREPARE'],
  ['POST', /^\/entries(\/bulk)?$/, 'EDIT_AMOUNTS'],
  ['PATCH', /^\/entries\/[^/]+$/, 'EDIT_AMOUNTS'],
  ['DELETE', /^\/entries\/[^/]+$/, 'EDIT_AMOUNTS'],
  ['GET', /^\/entries-excel\/template$/, 'EDIT_AMOUNTS'],
  ['GET', /^\/entries-excel\/refused$/, 'EDIT_AMOUNTS'],
  ['POST', /^\/entries-excel(\/check|\/refused)?$/, 'EDIT_AMOUNTS'],
  ['POST', /^\/late-joiners\/.+$/, 'EDIT_AMOUNTS'],
  ['POST', /^\/lock$/, 'LOCK'],
  ['GET', /^\/summary\/pdf$/, 'EXPORT'],
  ['POST', /^\/wps-file$/, 'EXPORT'],
  ['GET', /^\/payment-blocks\/export$/, 'EXPORT'],
  ['POST', /^\/payments\/(record|undo|received|received\/undo)$/, 'RECORD_PAYMENTS'],
  ['POST', /^\/transfers$/, 'RECORD_PAYMENTS'],
  ['POST', /^\/outside-payments\/(record|take-back)$/, 'PAY_OUTSIDE'],
];

const OF_GROUP: ReadonlyArray<readonly [method: string, rest: RegExp, right: Right]> = [
  ['GET', /^\/(people|members|settings|calculation-settings)$/, 'VIEW'],
  ['POST', /^\/runs$/, 'PREPARE'],
  ['PUT', /^\/(calculation-settings|settings)$/, 'CHANGE_SETTINGS'],
];

export interface GroupManagerMock {
  /** His role by pay group. Change it while a page is open: the next call follows it. */
  roles: Map<string, Role>;
  /** What the server refused, as "GET /v1/payroll/months/state". */
  refused: string[];
  /** How often his roles were read. */
  asked: number;
  /** In place of the answer of `my-pay-groups`. */
  answer: (() => Response | Promise<Response>) | null;
  /** He has a right in the company as well: only the read of his roles is answered here. */
  company?: boolean;
}

const refusal = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'mock', request_id: 'mock-request', details: [] } }, { status: 403 });

/** Asks `behind` for what his roles allow. Goes before the handlers of the company. */
export function asGroupManager(db: PayrollDb, manager: GroupManagerMock, behind: () => RequestHandler[]): RequestHandler[] {
  const has = (right: Right, groupId: string | null) => {
    const role = groupId ? manager.roles.get(groupId) : undefined;
    return !!role && ROLE_RIGHTS[role].includes(right);
  };
  const refuse = (request: Request) => {
    manager.refused.push(`${request.method} ${new URL(request.url).pathname}`);
    return refusal();
  };
  const seen = (groupId: string) => has('VIEW', groupId);

  /** `allowed_actions` lists what this reader may do (`Viewer::may`): a salary is carried with the company's right only. */
  const itemFor = (item: Schemas['RunPayments']['items'][number], groupId: string | null) => ({
    ...item,
    allowed_actions: has('RECORD_PAYMENTS', groupId) ? item.allowed_actions.filter((action) => action !== 'CARRY' && action !== 'UNDO_CARRY') : [],
  });

  async function payroll(request: Request): Promise<Response | undefined> {
    const path = new URL(request.url).pathname.replace(/^.*\/v1\/payroll/, '');
    if (path === '/my-pay-groups') {
      manager.asked += 1;
      if (manager.answer) return manager.answer();
      const items: Array<Schemas['MyPayGroup']> = payGroupsOf(db).groups.flatMap(({ id, legal_entity_id, name_ar, name_en }) => {
        const role = manager.roles.get(id);
        return role ? [{ pay_group_id: id, legal_entity_id, name_ar, name_en: name_en ?? null, role, rights: [...ROLE_RIGHTS[role]] }] : [];
      });
      return HttpResponse.json({ items });
    }
    if (manager.company) return undefined;
    if (request.method === 'GET' && ['/pay-groups', '/runs', '/months/overview'].includes(path)) {
      if (manager.roles.size === 0) return refuse(request);
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      const body = (await answer.json()) as { items: Array<Record<string, unknown>> };
      const groupOf = (item: Record<string, unknown>) =>
        path === '/runs' ? groupIdOfRun(db, item as unknown as Schemas['PayrollRun']) : String(path === '/pay-groups' ? item.id : item.pay_group_id);
      return HttpResponse.json({ ...body, items: body.items.filter((item) => seen(groupOf(item))) });
    }
    if (request.method === 'GET' && (path === '/insurance/people' || path === '/insurance/people/export')) {
      if (![...manager.roles.values()].some((role) => ROLE_RIGHTS[role].includes(path.endsWith('export') ? 'EXPORT' : 'VIEW'))) return refuse(request);
      const answer = await getResponse(behind(), request);
      if (!answer?.ok || path.endsWith('export')) return answer;
      const body = (await answer.json()) as Schemas['InsurancePersonPage'];
      const items = body.items.filter((item) => seen(item.pay_group_id));
      return HttpResponse.json({ ...body, items, total: items.length });
    }
    if (path === '/entry-names') return [...manager.roles.values()].some((role) => ROLE_RIGHTS[role].includes('EDIT_AMOUNTS')) ? undefined : refuse(request);
    if (path === '/calculation-settings/preview') {
      const { pay_group_id: group } = (await request.clone().json()) as Schemas['CalculationPreviewInput'];
      return has('VIEW', group ?? null) ? undefined : refuse(request);
    }
    // The log of his groups; one transfer, and its steps, by his role in the group of its run.
    const ofTransfer = /^\/transfers(?:\/([^/]+))?/.exec(path);
    if (ofTransfer) {
      const id = ofTransfer[1];
      const own = (one: Transfer): Transfer => ({ ...one, allowed_actions: one.allowed_actions.filter((action) => has(action === 'EXPORT' ? 'EXPORT' : 'RECORD_PAYMENTS', one.pay_group_id)) });
      if (!id && manager.roles.size === 0) return refuse(request);
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      if (!id) {
        const body = (await answer.json()) as Schemas['PayrollTransferPage'];
        return HttpResponse.json({ ...body, items: body.items.filter((one) => seen(one.pay_group_id)).map(own) });
      }
      const body = (await answer.json()) as Schemas['PayrollTransferDetail'];
      if (!has(request.method === 'GET' ? 'VIEW' : 'RECORD_PAYMENTS', body.transfer.pay_group_id)) return refuse(request);
      return HttpResponse.json({ ...body, transfer: own(body.transfer) });
    }
    const history = /^\/payslips\/([^/]+)\/payment-history$/.exec(path);
    if (history) {
      const runId = [...db.payslips].find(([, slips]) => slips.some(({ id }) => id === history[1]))?.[0];
      const run = db.runs.find(({ id }) => id === runId);
      if (!run || !seen(groupIdOfRun(db, run))) return refuse(request);
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      const body = (await answer.json()) as Schemas['SalaryPaymentHistory'];
      return HttpResponse.json({ ...body, item: itemFor(body.item, groupIdOfRun(db, run)) });
    }
    const [, kind, id, rest = ''] = /^\/(runs|pay-groups)\/([^/]+)(\/.*)?$/.exec(path) ?? [];
    const right = (kind === 'runs' ? OF_RUN : kind === 'pay-groups' ? OF_GROUP : []).find(([method, address]) => method === request.method && address.test(rest))?.[2];
    const run = kind === 'runs' ? db.runs.find((one) => one.id === id) : null;
    const groupId = kind === 'pay-groups' ? id! : run ? groupIdOfRun(db, run) : null;
    if (!right || !has(right, groupId)) return refuse(request);
    // Whom he could add is asked with the right to move people: the company's.
    if (rest === '/members' && new URL(request.url).searchParams.get('who') === 'OTHERS') return refuse(request);
    if (kind === 'pay-groups' && rest === '/settings') {
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      return HttpResponse.json({ ...((await answer.json()) as Schemas['PayGroupSettings']), may_change: has('CHANGE_SETTINGS', groupId) });
    }
    if (kind === 'runs' && rest === '/payment-blocks') {
      const answer = await getResponse(behind(), request);
      if (!answer?.ok || has('RECORD_PAYMENTS', groupId)) return answer;
      const body = (await answer.json()) as Schemas['RunPaymentBlocks'];
      return HttpResponse.json({ ...body, blocks: body.blocks.map((block) => ({ ...block, may_transfer: false, transfers: block.transfers.map((one) => ({ ...one, allowed_actions: [] })) })) });
    }
    if (kind === 'runs' && rest.startsWith('/payments')) {
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      const body = (await answer.json()) as Schemas['RunPayments'];
      const own = (item: Schemas['RunPayments']['items'][number]) => itemFor(item, groupId);
      return HttpResponse.json({ ...body, items: body.items.map(own), earlier: (body.earlier ?? []).map(own) });
    }
    if (kind === 'runs' && rest.startsWith('/outside-payments')) {
      const answer = await getResponse(behind(), request);
      if (!answer?.ok || has('PAY_OUTSIDE', groupId)) return answer;
      const body = (await answer.json()) as Schemas['OutsidePayments'];
      return HttpResponse.json({ ...body, items: body.items.map((item) => ({ ...item, allowed_actions: [] })) });
    }
    if (kind === 'pay-groups' && rest === '/people') {
      // Who approves and who works on the runs is changed with the company's rights only.
      const answer = await getResponse(behind(), request);
      if (!answer?.ok) return answer;
      const body = (await answer.json()) as Schemas['PayGroupPeople'];
      return HttpResponse.json({ ...body, may_change_approval: false, may_change_attendance_reviewer: false, roles: body.roles.map((role) => ({ ...role, may_assign: false })) });
    }
    return undefined;
  }

  return [
    http.all('*/v1/payroll/*', ({ request }) => payroll(request.clone()) as Promise<Response>),
    // What an employee reads of the company: neither its legal entities, its people nor its settings.
    ...['*/v1/tenancy/legal-entities', '*/v1/tenancy/settings', '*/v1/people/employees', '*/v1/settings/hub', '*/v1/reports/payroll'].map((path) => http.get(path, ({ request }) => (manager.company ? undefined : refuse(request)))),
  ];
}
