import { describe, expect, it } from 'vitest';
import { createStubApiClient, jsonResponse } from '@/test/apiStub';
import { loadEmployeeDirectory } from './employeeDirectory';

const TEAM = [{ id: 'e2', employee_code: 'EMP-0002', full_name_ar: 'خالد علي', full_name_en: 'Khalid Ali' }];
const FORBIDDEN = { error: { code: 'FORBIDDEN', message: 'no', request_id: null, details: [] } };

function recordingClient(employeesStatus: number) {
  const calls: string[] = [];
  const client = createStubApiClient((request) => {
    const path = new URL(request.url).pathname;
    calls.push(path);
    if (path === '/v1/people/team') return jsonResponse(200, { items: TEAM });
    return employeesStatus === 200
      ? jsonResponse(200, { items: [], page: { has_more: true, next_cursor: 'c' } })
      : jsonResponse(employeesStatus, FORBIDDEN);
  });
  return { client, calls };
}

describe('the employee directory (T-0141, UAT L7 + L16)', () => {
  it('never asks for the company list when the permission is known to be missing', async () => {
    const { client, calls } = recordingClient(403);
    const result = await loadEmployeeDirectory(client, { mayReadCompany: false, activeOnly: false });
    expect(calls).toEqual(['/v1/people/team']);
    expect(result.data).toEqual({ items: TEAM, truncated: false, scope: 'team' });
  });

  it('reads the company list when allowed', async () => {
    const { client, calls } = recordingClient(200);
    const result = await loadEmployeeDirectory(client, { mayReadCompany: true, activeOnly: true });
    expect(calls).toEqual(['/v1/people/employees']);
    expect(result.data).toEqual({ items: [], truncated: true, scope: 'company' });
  });

  it('falls back to the team when the server refuses the company list', async () => {
    const { client, calls } = recordingClient(403);
    const result = await loadEmployeeDirectory(client, { mayReadCompany: true, activeOnly: false });
    expect(calls).toEqual(['/v1/people/employees', '/v1/people/team']);
    expect(result.data?.scope).toBe('team');
  });

  it('keeps any other failure of the company list (no silent team)', async () => {
    const { client, calls } = recordingClient(500);
    const result = await loadEmployeeDirectory(client, { mayReadCompany: true, activeOnly: false });
    expect(calls).toEqual(['/v1/people/employees']);
    expect(result.response.status).toBe(500);
  });
});
