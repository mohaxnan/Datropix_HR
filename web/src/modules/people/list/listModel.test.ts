import { beforeEach, describe, expect, it } from 'vitest';
import { fieldColumn } from '../fields/fieldsModel';
import {
  CARDS,
  DEFAULT_COLUMNS,
  DEFAULT_ORDER,
  type EmployeeFilters,
  NO_FILTERS,
  activeCard,
  activeFilters,
  chipsOf,
  columnsKey,
  countsQuery,
  filtersFromUrl,
  listSearch,
  listTotal,
  loadLayout,
  nextOrder,
  offeredListColumns,
  orderFromUrl,
  pressCard,
  requestColumns,
  saveLayout,
  withoutChip,
} from '../listModel';
import { differsFromView, screenOfView, viewInput, viewProblem } from './viewModel';

// T-0243 W1–W3: the pure rules of the list (cards D1–D3, chips, order, columns D9, views D6).

const COUNTS = { all: 312, active: 284, new: 12, probation: 19, notice: 3, terminated: 28, documents: 7, without_user_account: 41, limited: false };
const UNIT = '0a000000-0000-4000-8000-000000000005';
const GROUP = '0f700000-0000-4000-8000-000000000001';
const with_ = (part: Partial<EmployeeFilters>): EmployeeFilters => ({ ...NO_FILTERS, ...part });

beforeEach(() => window.localStorage.clear());

describe('the count cards', () => {
  it('derives the pressed card from the filters, never stores it', () => {
    expect(activeCard(NO_FILTERS)).toBe('ALL');
    expect(activeCard(with_({ org_unit_id: UNIT }))).toBe('ALL');
    expect(activeCard(with_({ employment_state: 'NEW' }))).toBe('NEW');
    expect(activeCard(with_({ employment_state: 'ACTIVE', document_expiry: 'EXPIRED_OR_EXPIRING' }))).toBe('DOCUMENTS');
    expect(activeCard(with_({ employment_state: 'ACTIVE', user_account: 'NONE' }))).toBe('NEVER_SIGNED_IN');
    // Any other mix: no card pressed.
    expect(activeCard(with_({ employment_state: 'NEW', user_account: 'NONE' }))).toBeNull();
    expect(activeCard(with_({ document_expiry: 'EXPIRED' }))).toBeNull();
    expect(activeCard(with_({ employment_state: 'ACTIVE', document_expiry: 'EXPIRED_OR_EXPIRING', expiry_document: 'PASSPORT' }))).toBeNull();
  });

  it('presses one card at a time; pressing the pressed card returns to ALL', () => {
    const newOnes = pressCard(with_({ org_unit_id: UNIT }), 'NEW');
    expect(activeCard(newOnes)).toBe('NEW');
    const ended = pressCard(newOnes, 'TERMINATED');
    expect(activeCard(ended)).toBe('TERMINATED');
    expect(ended.org_unit_id).toBe(UNIT);
    expect(activeCard(pressCard(ended, 'TERMINATED'))).toBe('ALL');
    expect(activeCard(pressCard(NO_FILTERS, 'ALL'))).toBe('ALL');
    // A mixed state becomes the card.
    expect(activeCard(pressCard(with_({ employment_state: 'NEW', user_account: 'LINKED' }), 'PROBATION'))).toBe('PROBATION');
  });

  it('D3: the documents and never-signed-in cards ask for the people at work only', () => {
    expect(activeFilters(pressCard(NO_FILTERS, 'DOCUMENTS'))).toEqual({ employment_state: 'ACTIVE', document_expiry: 'EXPIRED_OR_EXPIRING' });
    expect(activeFilters(pressCard(NO_FILTERS, 'NEVER_SIGNED_IN'))).toEqual({ employment_state: 'ACTIVE', user_account: 'NONE' });
  });

  it('D2: the counts never carry the pressed card filters, and nothing else is dropped', () => {
    for (const card of CARDS) {
      const filters = pressCard(with_({ org_unit_id: UNIT, q: 'E10' }), card);
      expect(countsQuery(filters)).toEqual({ org_unit_id: UNIT, q: 'E10' });
    }
    // No card pressed: every filter counts.
    expect(countsQuery(with_({ employment_state: 'NEW', user_account: 'LINKED' }))).toEqual({ employment_state: 'NEW', user_account: 'LINKED' });
    // The documents window stays: the card's number is the list's number.
    const documents = { ...pressCard(NO_FILTERS, 'DOCUMENTS'), expiry_within_days: '60' };
    expect(activeCard(documents)).toBe('DOCUMENTS');
    expect(countsQuery(documents)).toEqual({ expiry_within_days: 60 });
  });

  it('the total of the list is the pressed card number, else ALL', () => {
    expect(listTotal(NO_FILTERS, COUNTS)).toBe(312);
    expect(listTotal(pressCard(NO_FILTERS, 'NEVER_SIGNED_IN'), COUNTS)).toBe(41);
    expect(listTotal(with_({ employment_state: 'NEW', user_account: 'LINKED' }), COUNTS)).toBe(312);
  });
});

describe('filters in the address', () => {
  it('reads every new filter and ignores what is not valid', () => {
    const search =
      '?employment_state=PROBATION&document_expiry=EXPIRING&expiry_document=ID&expiry_within_days=90&payment_details=MISSING' +
      `&contract_type=FIXED&hire_date_from=2025-01-01&hire_date_to=2025-12-31&group_id=${GROUP}&user_account=LINKED&status=INACTIVE`;
    const filters = filtersFromUrl(search);
    expect(activeFilters(filters)).toEqual({
      employment_state: 'PROBATION',
      document_expiry: 'EXPIRING',
      expiry_document: 'ID',
      expiry_within_days: 90,
      payment_details: 'MISSING',
      contract_type: 'FIXED',
      hire_date_from: '2025-01-01',
      hire_date_to: '2025-12-31',
      group_id: GROUP,
      user_account: 'LINKED',
      status: 'INACTIVE',
    });
    expect(filtersFromUrl(listSearch(filters, DEFAULT_ORDER, null))).toEqual(filters);
    const bad = filtersFromUrl('?employment_state=GONE&document_expiry=SOON&expiry_within_days=400&payment_details=x&contract_type=PART&group_id=12&user_account=MAYBE');
    expect(activeFilters(bad)).toEqual({});
  });

  it('keeps only requests the server accepts: no document detail alone, no reversed range', () => {
    expect(activeFilters(filtersFromUrl('?expiry_document=ID&expiry_within_days=10'))).toEqual({});
    expect(activeFilters(filtersFromUrl('?hire_date_from=2026-03-02&hire_date_to=2026-03-01'))).toEqual({});
  });

  it('carries the order and the view; an unknown order is the default', () => {
    const order = orderFromUrl('?sort=HIRE_DATE&descending=true');
    expect(order).toEqual({ sort: 'HIRE_DATE', descending: true });
    expect(orderFromUrl('?sort=SALARY&descending=true')).toEqual(DEFAULT_ORDER);
    expect(listSearch(NO_FILTERS, order, GROUP)).toBe(`?view=${GROUP}&sort=HIRE_DATE&descending=true`);
    expect(listSearch(NO_FILTERS, DEFAULT_ORDER, null)).toBe('');
  });
});

describe('chips', () => {
  it('shows a pressed card as one chip and ranges and documents as one chip each', () => {
    const filters = {
      ...pressCard(with_({ org_unit_id: UNIT, hire_date_from: '2025-01-01', hire_date_to: '2025-02-01', q: 'x' }), 'NEW'),
      document_expiry: 'EXPIRED' as const,
      expiry_document: 'ID' as const,
    };
    // NEW + documents = a mix: no card, so each is its own chip.
    expect(chipsOf(filters).map((chip) => (chip.kind === 'card' ? chip.card : chip.name))).toEqual([
      'org_unit_id',
      'employment_state',
      'document_expiry',
      'hire_date_from',
    ]);
    const card = pressCard(with_({ org_unit_id: UNIT }), 'DOCUMENTS');
    expect(chipsOf(card)).toEqual([{ kind: 'card', card: 'DOCUMENTS' }, { kind: 'filter', name: 'org_unit_id' }]);
    expect(activeFilters(withoutChip(card, { kind: 'card', card: 'DOCUMENTS' }))).toEqual({ org_unit_id: UNIT });
    expect(activeFilters(withoutChip(filters, { kind: 'filter', name: 'document_expiry' }))).not.toHaveProperty('expiry_document');
    expect(activeFilters(withoutChip(filters, { kind: 'filter', name: 'hire_date_from' }))).not.toHaveProperty('hire_date_to');
  });
});

describe('order', () => {
  it('first press ascending, second descending, third the default', () => {
    const first = nextOrder(DEFAULT_ORDER, 'HIRE_DATE');
    expect(first).toEqual({ sort: 'HIRE_DATE', descending: false });
    const second = nextOrder(first, 'HIRE_DATE');
    expect(second).toEqual({ sort: 'HIRE_DATE', descending: true });
    expect(nextOrder(second, 'HIRE_DATE')).toEqual(DEFAULT_ORDER);
    expect(nextOrder(second, 'NAME_AR')).toEqual({ sort: 'NAME_AR', descending: false });
  });
});

describe('columns (D9) and the page size (D12)', () => {
  it('offers personal columns with the right and identity ones only to a company-wide reader', () => {
    const none = offeredListColumns({ personal: false, companyWide: false });
    expect(none).not.toContain('MOBILE');
    expect(none).not.toContain('ID_NUMBER');
    expect(none).toContain('EMPLOYMENT_STATES');
    const all = offeredListColumns({ personal: true, companyWide: true });
    expect(all).toEqual(expect.arrayContaining(['MOBILE', 'PERSONAL_EMAIL', 'BIRTH_DATE', 'ID_NUMBER', 'PASSPORT_NUMBER', 'LEAVING_REASON']));
    expect(requestColumns(['EMPLOYEE_CODE', 'MOBILE', 'ID_NUMBER', 'PROBATION_END'])).toBe('MOBILE,ID_NUMBER');
  });

  it('remembers the page size with the columns, and the states column by default', () => {
    expect(DEFAULT_COLUMNS).toEqual(['EMPLOYEE_CODE', 'POSITION', 'ORG_UNIT', 'LEGAL_ENTITY', 'HIRE_DATE', 'EMPLOYMENT_STATES']);
    saveLayout('a', { columns: ['STATUS'], pageSize: 100 });
    expect(loadLayout('a')).toEqual({ columns: ['STATUS'], pageSize: 100 });
    window.localStorage.setItem(columnsKey('b'), '{"columns":["STATUS"],"pageSize":7}');
    expect(loadLayout('b').pageSize).toBe(25);
  });
});

describe('saved views (D6)', () => {
  const field = fieldColumn('0f500000-0000-4000-8000-000000000001');
  const screen = {
    columns: ['HIRE_DATE', field, 'EMPLOYEE_CODE'] as const,
    filters: with_({ q: '1000000001', employment_state: 'PROBATION', expiry_within_days: '', org_unit_id: UNIT }),
    order: { sort: 'PROBATION_END' as const, descending: false },
  };

  it('keeps columns, filters and order, never the search; the fields go after the standard columns', () => {
    const input = viewInput(' تجربة تنتهي ', false, screen);
    expect(input).toEqual({
      name: 'تجربة تنتهي',
      shared: false,
      columns: ['HIRE_DATE', 'EMPLOYEE_CODE'],
      filters: { employment_state: 'PROBATION', org_unit_id: UNIT, custom_columns: field.slice('field:'.length) },
      sort: { column: 'PROBATION_END', descending: false },
    });
    expect(JSON.stringify(input)).not.toContain('1000000001');
    const back = screenOfView(input as never);
    expect(back.columns).toEqual(['HIRE_DATE', 'EMPLOYEE_CODE', field]);
    expect(back.filters.q).toBe('');
    expect(back.order).toEqual(screen.order);
    expect(viewInput('x', false, { ...screen, order: DEFAULT_ORDER }).sort).toBeNull();
  });

  it('ignores what an old view holds that the screen does not know', () => {
    const back = screenOfView({ columns: ['SALARY', 'STATUS'], filters: { employment_state: 'GONE' as never, expiry_within_days: 30 }, sort: { column: 'SALARY' } });
    expect(back).toEqual({ columns: ['STATUS'], filters: NO_FILTERS, order: DEFAULT_ORDER });
  });

  it('says "modified" when columns, filters or order differ, not for a search', () => {
    const view = { ...viewInput('v', false, screen), id: 'v', mine: true, version: 1, updated_at: '', shared: false } as never;
    const same = screenOfView(view);
    expect(differsFromView(view, { ...same, filters: { ...same.filters, q: 'other' } })).toBe(false);
    expect(differsFromView(view, { ...same, order: DEFAULT_ORDER })).toBe(true);
    expect(differsFromView(view, { ...same, columns: [...same.columns].reverse() })).toBe(true);
  });

  it('maps each refusal to its message', () => {
    const failure = (kind: string, code: string, field?: string, detail?: string) => ({ kind, code, details: field ? [{ field, code: detail! }] : [] });
    expect(viewProblem(failure('error', 'CONFLICT', 'name', 'DUPLICATE'), false, true)).toBe('nameTaken');
    expect(viewProblem(failure('error', 'VALIDATION_FAILED', 'name', 'TOO_MANY'), false, true)).toBe('tooMany');
    expect(viewProblem(failure('error', 'VALIDATION_FAILED', 'name', 'INVALID_VALUE'), false, true)).toBe('name');
    expect(viewProblem(failure('denied', 'FORBIDDEN'), true, true)).toBe('shareRefused');
    expect(viewProblem(failure('denied', 'FORBIDDEN'), false, true)).toBe('notYours');
    expect(viewProblem(failure('denied', 'FORBIDDEN'), false, false)).toBeNull();
    expect(viewProblem(failure('error', 'NOT_FOUND'), false, true)).toBe('gone');
    expect(viewProblem(failure('error', 'CONFLICT', 'expected_version', 'STALE_VERSION'), false, true)).toBe('stale');
    expect(viewProblem(failure('error', 'VALIDATION_FAILED', 'columns', 'INVALID_VALUE'), false, true)).toBeNull();
  });
});
