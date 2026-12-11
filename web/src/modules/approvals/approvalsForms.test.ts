import { describe, expect, it } from 'vitest';
import type { Chain } from './approvalsTypes';
import {
  chainValues,
  conditionModel,
  moveItem,
  newStep,
  parseScalar,
  rowsToFacts,
  serverFieldErrors,
  stepErrorPath,
  toCondition,
  toStepSpec,
  validateChain,
  validateDelegation,
  validateStep,
  validateType,
} from './approvalsForms';

describe('facts', () => {
  it('types values: whole numbers (incl. Arabic-Indic digits), booleans, else text', () => {
    expect(parseScalar('12')).toBe(12);
    expect(parseScalar('١٢')).toBe(12);
    expect(parseScalar('true')).toBe(true);
    expect(parseScalar('12.5')).toBe('12.5');
    expect(parseScalar(' bank ')).toBe('bank');
  });

  it('drops empty rows, flags bad names, duplicates and missing values', () => {
    const result = rowsToFacts([
      { name: 'days', value: '3' },
      { name: '', value: '' },
      { name: 'Days', value: '1' },
      { name: 'days', value: '4' },
      { name: 'note', value: '' },
    ]);
    expect(result.facts).toEqual({ days: 3 });
    expect(result.hasErrors).toBe(true);
    expect(result.errors[2]!.name).toBe('approvals:submit.factNameInvalid');
    expect(result.errors[3]!.name).toBe('approvals:submit.factDuplicate');
    expect(result.errors[4]!.value).toBe('approvals:form.required');
  });
});

describe('conditions', () => {
  it('round-trips a one-level condition through the editor model', () => {
    const condition = {
      any: [
        { field: 'request.days', op: 'gt', value: 5 },
        { field: 'employee.grade', op: 'in', value: ['g7', 'g8'] },
        { field: 'request.urgent', op: 'is_set' },
      ],
    };
    const model = conditionModel(condition);
    expect(model).toEqual({
      kind: 'simple',
      join: 'any',
      rows: [
        { field: 'request.days', op: 'gt', value: '5' },
        { field: 'employee.grade', op: 'in', value: 'g7, g8' },
        { field: 'request.urgent', op: 'is_set', value: '' },
      ],
    });
    expect(toCondition(model).condition).toEqual(condition);
  });

  it('keeps a nested condition as it is, and no rows = no condition', () => {
    const nested = { all: [{ any: [{ field: 'request.days', op: 'gt', value: 5 }] }] };
    const model = conditionModel(nested);
    expect(model.kind).toBe('complex');
    expect(toCondition(model).condition).toBe(nested);
    expect(toCondition(conditionModel(null)).condition).toBeNull();
  });

  it('checks fields and values like the server', () => {
    const result = toCondition({
      kind: 'simple',
      join: 'all',
      rows: [
        { field: 'days', op: 'eq', value: '1' },
        { field: 'request.days', op: 'gt', value: 'true' },
        { field: 'request.kind', op: 'in', value: ' , ' },
      ],
    });
    expect(result.hasErrors).toBe(true);
    expect(result.errors).toEqual([
      { field: 'approvals:chains.fieldInvalid' },
      { value: 'approvals:chains.valueNumber' },
      { value: 'approvals:form.required' },
    ]);
  });
});

describe('steps and chains', () => {
  it('sends only the fields of the chosen actor', () => {
    const person = { ...newStep(), actor: 'PERSON' as const, membership_id: 'AAAAAAAA-0000-4000-8000-000000000001', role_code: 'x' };
    expect(toStepSpec(person)).toEqual({
      actor: 'PERSON',
      membership_id: 'aaaaaaaa-0000-4000-8000-000000000001',
      sla_days: 2,
      on_timeout: 'ESCALATE',
    });
    expect(toStepSpec({ ...newStep(), manager_level: '2' })).toEqual({
      actor: 'DIRECT_MANAGER',
      manager_level: 2,
      sla_days: 2,
      on_timeout: 'ESCALATE',
    });
    expect(validateStep({ ...newStep(), actor: 'ROLE', role_code: 'HR Admin', sla_days: '91' })).toEqual({
      role_code: 'approvals:picker.roleInvalid',
      sla_days: 'approvals:chains.slaInvalid',
    });
  });

  it('moves steps and refuses an empty chain', () => {
    expect(moveItem(['a', 'b', 'c'], 2, -1)).toEqual(['a', 'c', 'b']);
    expect(moveItem(['a', 'b'], 0, -1)).toEqual(['a', 'b']);
    const values = { ...chainValues(null), name: 'x', steps: [] };
    expect(validateChain(values).errors.steps).toBe('approvals:chains.needStep');
  });

  it('defaults a new chain above the existing ones', () => {
    const existing = [{ priority: 200 }, { priority: 100 }] as Chain[];
    expect(chainValues(null, existing).priority).toBe('210');
    expect(chainValues(null, []).priority).toBe('100');
  });
});

describe('types, delegations, server errors', () => {
  it('checks a new type code and both names', () => {
    expect(validateType({ code: 'Leave', name_ar: '', name_en: 'x', submit_mode: 'SELF', enabled: true }, true)).toEqual({
      code: 'approvals:types.codeInvalid',
      name_ar: 'approvals:form.required',
    });
  });

  it('checks delegation dates and refuses yourself', () => {
    const me = '44444444-4444-4444-8444-444444444444';
    expect(validateDelegation({ to_membership_id: me, request_type_id: '', starts_on: '2026-12-10', ends_on: '2026-12-01' }, me)).toEqual({
      to_membership_id: 'approvals:delegations.sameAsFrom',
      ends_on: 'approvals:delegations.endBeforeStart',
    });
    expect(
      validateDelegation({ to_membership_id: '55555555-5555-4555-8555-555555555555', request_type_id: '', starts_on: '2026-01-01', ends_on: '2027-01-03' }, me),
    ).toEqual({ ends_on: 'approvals:delegations.tooLong' });
  });

  it('maps server details to the form fields', () => {
    expect(
      serverFieldErrors(
        [
          { field: 'code', code: 'DUPLICATE' },
          { field: 'priority', code: 'DUPLICATE' },
          { field: 'other', code: 'X' },
        ],
        ['code', 'priority'] as const,
        { 'priority:DUPLICATE': 'approvals:chains.priorityTaken' },
      ),
    ).toEqual({ code: 'approvals:types.duplicate', priority: 'approvals:chains.priorityTaken' });
    expect(stepErrorPath('steps[3].role_code')).toEqual({ index: 3, field: 'role_code' });
  });
});
