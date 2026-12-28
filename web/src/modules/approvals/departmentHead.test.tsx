import { configure, screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { MOCK_COLLEAGUE, createApprovalsDb, createApprovalsHandlers, submitMockRequest } from '@/mocks/approvalsHandlers';
import { departmentHeadFor } from '@/mocks/departmentHeads';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import type { StepSpec } from './approvalsTypes';
import { RequestDetailPage } from './RequestDetailPage';
import { RequestTypeDesigner } from './designer/RequestTypeDesigner';

configure({ asyncUtilTimeout: 8_000 });

const AT = '2026-12-11T09:00:00Z';
const HEAD: StepSpec = { actor: 'DEPARTMENT_HEAD', sla_days: 2, on_timeout: 'ESCALATE' };
const HR: StepSpec = { actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' };

/** The mock company with people and heads; every path of the general HR request gets `steps`. */
function mockApi(steps: StepSpec[], extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 12 });
  const db = createApprovalsDb({ withRequests: false });
  db.departmentHead = (subjectRef, requester) => departmentHeadFor(people, subjectRef, requester);
  const type = db.types.find((candidate) => candidate.name_en === 'General HR request')!;
  for (const chain of db.chains) if (chain.request_type_id === type.id) chain.steps = steps;
  const leave = db.chains.find((chain) => chain.name === 'المسار العام' && !chain.condition)!;
  leave.steps = steps;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createApprovalsHandlers(db)]);
  const submit = (subject: string, requester = MOCK_COLLEAGUE) =>
    submitMockRequest(db, requester, { request_type_code: 'leave.annual', subject_ref: subject }, AT);
  return { client, db, people, type, submit };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('the request page (T-0171)', () => {
  it('waits for the head of the unit by name', async () => {
    const { client, submit } = mockApi([HEAD, HR]);
    // Employee 2 works in and heads Operations: his own request goes to the unit above.
    const request = submit(employeeId(2));
    expect(request.assignee?.id).toBe(employeeId(1));
    renderScreen(<RequestDetailPage id={request.id} />, { client });
    const path = within(await screen.findByRole('region', { name: 'مسار الموافقة' }));
    expect(path.getByRole('listitem', { current: 'step' })).toHaveTextContent('سارة النموذجي');
  });

  it('says why a step was handed on, and to whom by name', async () => {
    const { client, people, submit } = mockApi([HEAD, HR]);
    people.heads.clear();
    renderScreen(<RequestDetailPage id={submit(employeeId(2)).id} />, { client });
    const history = within(await screen.findByRole('region', { name: 'السجل' }));
    expect(history.getByText('حُوّلت الخطوة: لا يوجد رئيس قسم يمكنه اعتمادها')).toBeInTheDocument();
    expect(history.getByText(/إلى مدير الموارد البشرية/)).toBeInTheDocument();
    const path = within(screen.getByRole('region', { name: 'مسار الموافقة' }));
    // The step itself, what happened on it, and the one it waits for now: all by name, no role code (T-0184).
    expect(path.getAllByText(/مدير الموارد البشرية/)).toHaveLength(3);
    expect(path.queryByText(/hr_admin/)).toBeNull();
  });

  it('shows a step that was passed over in the history and on the path, never as approved', async () => {
    const { client, people, submit } = mockApi([{ ...HEAD, if_no_actor: 'SKIP' }, HR]);
    people.heads.clear();
    const request = submit(employeeId(2));
    expect(request.current_step).toBe(2);
    renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en' });
    const history = within(await screen.findByRole('region', { name: 'History' }));
    expect(history.getByText('Step skipped: there is no department head who can approve it')).toBeInTheDocument();
    const steps = within(screen.getByRole('region', { name: 'Approval path' })).getAllByRole('listitem');
    expect(steps[0]).toHaveTextContent('Skipped, not approved');
    expect(steps[0]).not.toHaveTextContent('Done');
  });

  it('never skips the last step', () => {
    const { people, submit } = mockApi([{ ...HEAD, if_no_actor: 'SKIP' }]);
    people.heads.clear();
    expect(submit(employeeId(2))).toMatchObject({ current_step: 1, assignee_role_code: 'hr_admin' });
  });

  it('has its own sentence for no_actor, and keeps the time-limit one for a timeout', async () => {
    const { client, db, submit } = mockApi([HR]);
    const request = submit(employeeId(2));
    const base = db.history.at(-1)!;
    db.history.push(
      { ...base, id: '30000000-0000-4000-8000-0000000000f1', event: 'ESCALATE', reason: 'no_actor', to_role_code: 'owner' },
      { ...base, id: '30000000-0000-4000-8000-0000000000f2', event: 'ESCALATE', reason: 'timeout' },
    );
    renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en' });
    const history = within(await screen.findByRole('region', { name: 'History' }));
    expect(history.getByText('Step handed on: nobody can approve it')).toBeInTheDocument();
    expect(history.getByText(/to Company owner/)).toBeInTheDocument();
    expect(history.getByText('Escalated after the time limit passed')).toBeInTheDocument();
  });
});

describe('the designer (T-0171)', () => {
  const open = (id: string, tab: string) => window.history.replaceState(null, '', `/admin/request-types/${id}?tab=${tab}`);

  it('warns on the paths tab with the counts and a link, and in the path dialog', async () => {
    const { client, type } = mockApi([HEAD, HR]);
    open(type.id, 'paths');
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    expect(await screen.findByText('Departments without a head who can approve: 3')).toBeInTheDocument();
    expect(screen.getByText('For 3 of them, requests go to the head of a department above.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Show them on the organization chart' })).toHaveAttribute('href', '/people/org');
    await user.click(screen.getByRole('button', { name: 'Add approval path' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.queryByText(/Departments without a head/)).not.toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText('Approver'), 'DEPARTMENT_HEAD');
    expect(await dialog.findByText('Departments without a head who can approve: 3')).toBeInTheDocument();
  });

  it('stays quiet when no path uses the step', async () => {
    const { client, type } = mockApi([HR]);
    open(type.id, 'paths');
    renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Add approval path' })).toBeInTheDocument();
    expect(screen.queryByText(/without a head/)).not.toBeInTheDocument();
  });

  it('says it cannot check when the user may not read the units', async () => {
    const denied = http.get('*/v1/people/org-units/without-head', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
    );
    const { client, type } = mockApi([HEAD], [denied]);
    open(type.id, 'paths');
    renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    expect(await screen.findByText(/You do not have permission to see which departments have no head/)).toBeInTheDocument();
  });

  it.each([
    ['handed on', HEAD, /the step goes to the HR admin\.$/],
    ['skipped', { ...HEAD, if_no_actor: 'SKIP' } as StepSpec, /above it; the step will be skipped\.$/],
  ])('explains in the test tab that the step is %s', async (_, step, sentence) => {
    const { client, people, type } = mockApi([step, HR]);
    people.heads.clear();
    open(type.id, 'test');
    const { user } = renderScreen(<RequestTypeDesigner id={type.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Try it' }));
    expect(await screen.findByText(sentence)).toBeInTheDocument();
  });
});
