import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { EmployeeDraft, EmployeeDraftData } from '@/modules/people/drafts/draftsApi';
import type { SummaryPart } from '@/modules/people/file/SummaryDialog';
import type { ContractInput, EmployeeInput } from '@/modules/people/peopleTypes';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

/** People who are not entered completely yet, and the printed summary (T-0210), with the server's rules. */
export interface DraftDb {
  drafts: EmployeeDraft[];
  /** Every printed summary, as the audit log would have it (tests read it). */
  prints: Array<{ employee: string; parts: SummaryPart[]; language: string }>;
}

const KEEP_DAYS = 30;
const MAX_OPEN = 100;
const REQUIRED = [
  'employee_code',
  'first_name_ar',
  'family_name_ar',
  'first_name_en',
  'family_name_en',
  'nationality',
  'gender',
  'hire_date',
  'legal_entity_id',
] as const;
const CONTRACT_REQUIRED = ['contract_type', 'start_date', 'weekly_hours', 'basic_salary'] as const;

let sequence = 0;
const inDays = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString();

export function newDraft(db: PeopleDb, data: EmployeeDraftData, { days = KEEP_DAYS, by = 0 as number | null } = {}): EmployeeDraft {
  const creator = by === null ? undefined : db.employees[by];
  return {
    id: `0f100000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`,
    version: 1,
    created_by: creator
      ? { id: creator.id, employee_code: creator.employee_code, full_name_ar: creator.full_name_ar, full_name_en: creator.full_name_en }
      : null,
    created_at: inDays(days - KEEP_DAYS),
    updated_at: inDays(days - KEEP_DAYS),
    expires_at: inDays(days),
    data,
  };
}

/** Two unfinished people for the demo. */
export function seedDrafts(db: PeopleDb): void {
  db.drafts.drafts.push(
    newDraft(db, {
      step: 'job',
      first_name_ar: 'ريم',
      family_name_ar: 'النموذجي',
      first_name_en: 'Reem',
      family_name_en: 'Alnamuthaji',
      gender: 'FEMALE',
      nationality: 'SAU',
      hire_date: addDays(db.today, 14),
    }),
    newDraft(db, { step: 'person', first_name_ar: 'ياسر', nationality: 'SAU' }, { days: 4, by: null }),
  );
}

const short = (first?: string | null, family?: string | null) => [first, family].filter((part) => part?.trim()).join(' ') || null;
const empty = (value: unknown) => value === null || value === undefined || (typeof value === 'string' && value.trim() === '');

function missing(data: EmployeeDraftData) {
  const contract = data.contract;
  return [
    ...REQUIRED.filter((field) => empty(data[field])).map((field) => ({ field: field as string, code: 'REQUIRED' })),
    ...(contract ? CONTRACT_REQUIRED.filter((field) => empty(contract[field])).map((field) => ({ field: `contract.${field}`, code: 'REQUIRED' })) : []),
  ];
}

/**
 * Finishes a draft with `data`: the checks of finishing, the employee and his contract, the draft gone. The finish call
 * uses the draft's own data; publishing a pre-hire file (T-0264 S2) the draft with the accepted values.
 */
export function finishWith<T extends { id: string }>(
  db: PeopleDb,
  draftId: string,
  data: EmployeeDraftData,
  add: (employee: EmployeeInput, contract: ContractInput | null) => Response | T,
): Response | T {
  const problems = missing(data);
  if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
  const { contract, ...employee } = data;
  const made = add(
    employee as EmployeeInput,
    contract ? ({ ...contract, housing_allowance: contract.housing_allowance ?? 0, other_allowances: contract.other_allowances ?? 0 } as ContractInput) : null,
  );
  if (made instanceof Response) return made;
  db.drafts.drafts = db.drafts.drafts.filter((draft) => draft.id !== draftId);
  return made;
}

/** `add` makes the employee and his contract like the calls for entering him at once. */
export function createDraftHandlers(
  db: PeopleDb,
  add: (employee: EmployeeInput, contract: ContractInput | null) => Response | { id: string },
): RequestHandler[] {
  const store = db.drafts;
  const open = () => store.drafts.filter((draft) => Date.parse(draft.expires_at) > Date.now());
  const find = (id: unknown) => open().find((draft) => draft.id === id);
  const changed = () => errorBody(409, 'CONFLICT', [{ field: 'version', code: 'DRAFT_CHANGED' }]);
  const remove = (id: string) => {
    store.drafts = store.drafts.filter((draft) => draft.id !== id);
  };
  return [
    http.get('*/v1/people/employee-drafts', () =>
      HttpResponse.json({
        items: open()
          .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
          .map(({ id, data, created_by, updated_at, expires_at }) => ({
            id,
            employee_code: data.employee_code || null,
            name_ar: short(data.first_name_ar, data.family_name_ar),
            name_en: short(data.first_name_en, data.family_name_en),
            created_by,
            updated_at,
            expires_at,
          })),
      }),
    ),
    http.post('*/v1/people/employee-drafts', async ({ request }) => {
      if (open().length >= MAX_OPEN) return errorBody(409, 'CONFLICT', [{ field: 'drafts', code: 'LIMIT_REACHED' }]);
      const draft = newDraft(db, (await request.json()) as EmployeeDraftData);
      store.drafts.push(draft);
      return HttpResponse.json(draft, { status: 201 });
    }),
    http.get('*/v1/people/employee-drafts/:id', ({ params }) => {
      const draft = find(params.id);
      return draft ? HttpResponse.json(draft) : errorBody(404, 'NOT_FOUND');
    }),
    http.put('*/v1/people/employee-drafts/:id', async ({ params, request }) => {
      const draft = find(params.id);
      if (!draft) return errorBody(404, 'NOT_FOUND');
      const body = (await request.json()) as { version: number; data: EmployeeDraftData };
      if (body.version !== draft.version) return changed();
      const next = { ...draft, version: draft.version + 1, data: body.data, updated_at: inDays(0), expires_at: inDays(KEEP_DAYS) };
      store.drafts = store.drafts.map((one) => (one.id === draft.id ? next : one));
      return HttpResponse.json(next);
    }),
    http.delete('*/v1/people/employee-drafts/:id', ({ params }) => {
      const draft = find(params.id);
      if (!draft) return errorBody(404, 'NOT_FOUND');
      remove(draft.id);
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/people/employee-drafts/:id/finish', async ({ params, request }) => {
      const draft = find(params.id);
      if (!draft) return errorBody(404, 'NOT_FOUND');
      if (((await request.json()) as { version: number }).version !== draft.version) return changed();
      const made = finishWith(db, draft.id, draft.data, add);
      return made instanceof Response ? made : HttpResponse.json(made, { status: 201 });
    }),
    http.post('*/v1/people/employees/:id/summary/pdf', async ({ params, request }) => {
      const employee = db.employees.find((one) => one.id === params.id);
      if (!employee) return errorBody(404, 'NOT_FOUND');
      const { parts, language } = (await request.json()) as { parts: SummaryPart[]; language?: string };
      if (parts.length === 0) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'parts', code: 'REQUIRED' }]);
      store.prints.push({ employee: employee.id, parts, language: language ?? 'AR' });
      return new HttpResponse(new Blob(['%PDF-1.7 mock'], { type: 'application/pdf' }));
    }),
  ];
}
