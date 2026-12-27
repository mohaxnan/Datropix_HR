import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers, mockHoursWarning } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { emptyKindValues, kindServerErrors, toKindInput, validateKind, withKind } from './contractForm';
import { EmployeeProfilePage } from './EmployeeProfilePage';

vi.setConfig({ testTimeout: 20_000 });

const FIRST_ID = employeeId(0);

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('kind of employment rules (T-0244 S8, as contracts.rs)', () => {
  it('the end-of-service choice follows the kind until HR sets it himself', () => {
    const partTime = withKind(emptyKindValues(), 'PART_TIME');
    expect(partTime.eos_applies).toBe(false);
    expect(withKind(partTime, 'FULL_TIME').eos_applies).toBe(true);
    const chosen = { ...partTime, eos_applies: true, eosChosen: true };
    expect(withKind(chosen, 'FULL_TIME').eos_applies).toBe(true);
    expect(withKind(chosen, 'PART_TIME').eos_applies).toBe(true);
  });

  it('full time: the award always applies (Labor Law Arts. 84 and 8), whatever was chosen before', () => {
    const off = { ...withKind(emptyKindValues(), 'PART_TIME'), eos_applies: false, eosChosen: true };
    expect(withKind(off, 'FULL_TIME').eos_applies).toBe(true);
    expect(toKindInput({ ...emptyKindValues(), eos_applies: false }).eos_applies).toBe(true);
    expect(kindServerErrors([{ field: 'eos_applies', code: 'EOS_REQUIRED_FULL_TIME' }])).toEqual({ eos_applies: 'people:contractForm.error.eosFullTime' });
  });

  it('part time only on a fixed term; work days 1–7', () => {
    const partTime = withKind(emptyKindValues(), 'PART_TIME');
    expect(validateKind(partTime, 'INDEFINITE')).toEqual({ contract_type: 'people:contractForm.error.partTimeFixed' });
    expect(validateKind(partTime, 'FIXED')).toEqual({});
    expect(validateKind({ ...partTime, work_days_per_week: '8' }, 'FIXED')).toEqual({ work_days_per_week: 'people:contractForm.error.workDays' });
    expect(validateKind({ ...partTime, work_days_per_week: '٤' }, 'FIXED')).toEqual({});
    expect(toKindInput({ ...partTime, work_days_per_week: '٤' })).toEqual({ employment_kind: 'PART_TIME', work_days_per_week: 4, eos_applies: false });
    expect(toKindInput(emptyKindValues()).work_days_per_week).toBeNull();
    expect(kindServerErrors([{ field: 'contract_type', code: 'PART_TIME_FIXED_ONLY' }])).toEqual({ contract_type: 'people:contractForm.error.partTimeFixed' });
  });

  it('the hours warning compares with half the usual day (8 hours in the mock)', () => {
    expect(mockHoursWarning('PART_TIME', 20, null)).toBe('WORK_DAYS_MISSING');
    expect(mockHoursWarning('PART_TIME', 20, 5)).toBe('PART_TIME_HOURS_NOT_BELOW_HALF'); // 40 = 8 × 5
    expect(mockHoursWarning('PART_TIME', 19, 5)).toBeNull();
    expect(mockHoursWarning('FULL_TIME', 19, 5)).toBe('FULL_TIME_HOURS_BELOW_HALF');
    expect(mockHoursWarning('FULL_TIME', 48, null)).toBeNull();
  });
});

describe('the contract dialog with the kind of employment', () => {
  it('refuses part time on an open-ended contract, saves it fixed term and shows the server hours warning', async () => {
    const db = createPeopleDb({ count: 2 });
    const client = createMockApiClient(createPeopleHandlers(db));
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Contract' }));
    await user.click(await screen.findByRole('button', { name: 'Add contract' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add contract' }));
    const eos = dialog.getByRole('checkbox', { name: 'The end-of-service award applies under the contract' });
    expect(eos).toBeChecked();
    expect(eos).toBeDisabled();
    expect(eos).toHaveAccessibleDescription(/a contract term cannot remove it.*doesn't read this choice yet/);
    await user.selectOptions(dialog.getByLabelText(/^Full or part time/), 'PART_TIME');
    expect(eos).not.toBeChecked();
    expect(eos).toBeEnabled();
    await user.type(dialog.getByLabelText(/Basic salary/), '4000');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByLabelText(/^Contract type/)).toHaveAccessibleDescription(/A part-time contract is always fixed term/);

    await user.selectOptions(dialog.getByLabelText(/^Contract type/), 'FIXED');
    await user.type(dialog.getByLabelText(/^End date/), '2027-12-31');
    const hours = dialog.getByLabelText(/Weekly working hours/);
    await user.clear(hours);
    await user.type(hours, '30');
    await user.type(dialog.getByLabelText(/^Working days a week/), '5');
    await user.click(dialog.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('Contract added.')).toBeInTheDocument();
    expect(db.contracts.get(FIRST_ID)![0]).toMatchObject({ employment_kind: 'PART_TIME', work_days_per_week: 5, eos_applies: false, weekly_hours: 30 });
    // 30 hours over 5 days is not below half of 8 hours a day: a warning, never a refusal.
    expect(screen.getByText(/The hours are not less than half the company's usual working day/)).toBeInTheDocument();
    expect(screen.getAllByText('Part time').length).toBeGreaterThan(0);
    expect(screen.getByText("Doesn't apply under the contract")).toBeInTheDocument();
    expect(screen.getAllByText(/The end-of-service calculation doesn't read this choice yet/).length).toBeGreaterThan(0);
  });
});
