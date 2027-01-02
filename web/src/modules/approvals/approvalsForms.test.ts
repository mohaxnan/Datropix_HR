import { actionErrorPath, newAction, toAfterAction, validateAction } from './afterActions';
import { describe, expect, it } from 'vitest';
import { type Chain, approvesWithoutPerson, noPersonAfter, silenceRefused, stepRules, timeoutChoices } from './approvalsTypes';
import {
  chainInputOf,
  chainOrder,
  chainValues,
  conditionErrorPath,
  conditionModel,
  reorderPlan,
  shadowedChains,
  moveItem,
  newStep,
  parseScalar,
  rowsToFacts,
  serverFieldErrors,
  stepErrorPath,
  stepValues,
  toCondition,
  toStepSpec,
  validateChain,
  validateDelegation,
  validateStep,
  validateType,
  freePlace,
  pathsLeftWithout,
  isLastFallback,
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

describe('stored conditions in the path editor', () => {
  const lists = { lists: true } as const;

  it('keeps text that looks like a number as text when another value is added', () => {
    const saved = { all: [{ field: 'request.violation_code', op: 'in', value: ['101'] }] };
    const model = conditionModel(saved, lists);
    if (model.kind !== 'simple') throw new Error('simple expected');
    const next = { ...model, rows: [{ ...model.rows[0]!, value: '101, 205' }] };
    expect(toCondition(next, { saved }).condition).toEqual({ all: [{ field: 'request.violation_code', op: 'in', value: ['101', '205'] }] });
  });

  it('keeps a list value that holds a comma read-only, and the list operators only where they are known', () => {
    const comma = { all: [{ field: 'request.note', op: 'in', value: ['a, b', 'c'] }] };
    expect(conditionModel(comma, lists)).toEqual({ kind: 'complex', raw: comma });
    const groups = { all: [{ field: 'employee.group_ids', op: 'has_any', value: ['x'] }] };
    expect(conditionModel(groups, lists).kind).toBe('simple');
    expect(conditionModel(groups).kind).toBe('complex');
  });

  it('reads the place of a refused condition', () => {
    expect(conditionErrorPath('condition.any[2].value')).toEqual({ row: 2, part: 'value' });
    expect(conditionErrorPath('condition.op')).toEqual({ row: 0, part: 'op' });
    expect(conditionErrorPath('condition.all[0].any[1].op')).toBeNull();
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

  // The step is sent whole: without its employee the server refuses the path (REQUIRED_FOR_REASSIGN).
  it('keeps who takes over a step that waited too long', () => {
    const stored = { actor: 'DIRECT_MANAGER' as const, manager_level: 1, sla_days: 2, on_timeout: 'REASSIGN' as const, reassign_to_membership_id: 'aaaaaaaa-0000-4000-8000-000000000001' };
    expect(toStepSpec(stepValues(stored))).toEqual(stored);
    // Another choice names nobody (ONLY_FOR_REASSIGN).
    expect(toStepSpec({ ...stepValues(stored), on_timeout: 'ESCALATE' })).not.toHaveProperty('reassign_to_membership_id');
    expect(validateStep({ ...stepValues(stored), reassign_to: '', sla_days: '0' })).toEqual({
      reassign_to: 'approvals:form.required',
      sla_days: 'approvals:chains.reassignNeedsDays',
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

  it('asks for manager levels 1 to 5 (T-0236)', () => {
    expect(validateStep({ ...newStep(), manager_level: '5' })).toEqual({});
    expect(validateStep({ ...newStep(), manager_level: '٥' })).toEqual({});
    expect(validateStep({ ...newStep(), manager_level: '6' })).toEqual({ manager_level: 'approvals:form.invalid' });
    expect(validateStep({ ...newStep(), manager_level: '0' })).toEqual({ manager_level: 'approvals:form.invalid' });
    expect(toStepSpec({ ...newStep(), manager_level: '4', if_no_actor: 'SKIP' })).toEqual({
      actor: 'DIRECT_MANAGER',
      manager_level: 4,
      sla_days: 2,
      on_timeout: 'ESCALATE',
      if_no_actor: 'SKIP',
    });
  });

  it('sends a step the system decides with nobody, no time limit and no "if nobody" rule', () => {
    // Left-overs of the step kind chosen before are dropped, whatever was typed.
    const typed = { ...newStep(), membership_id: 'x', role_code: 'hr_admin', sla_days: '91', on_timeout: 'AUTO_APPROVE' as const, if_no_actor: 'SKIP' as const };
    expect(toStepSpec({ ...typed, actor: 'AUTO_APPROVE' })).toEqual({ actor: 'AUTO_APPROVE', sla_days: 0, on_timeout: 'ESCALATE' });
    expect(toStepSpec({ ...typed, actor: 'AUTO_REJECT' })).toEqual({ actor: 'AUTO_REJECT', sla_days: 0, on_timeout: 'ESCALATE' });
    expect(validateStep({ ...typed, actor: 'AUTO_APPROVE' })).toEqual({});
  });

  it('refuses "the system approves it" on a money type, never "the system rejects it"', () => {
    const steps = [
      { ...newStep(), actor: 'AUTO_REJECT' as const },
      { ...newStep(), actor: 'AUTO_APPROVE' as const },
    ];
    const values = { ...chainValues(null), name: 'x', steps };
    expect(validateChain(values).input).not.toBeNull();
    const money = validateChain(values, { rules: stepRules({ code: 'loan' }) });
    expect(money.input).toBeNull();
    expect(money.errors.stepErrors).toEqual([{}, { actor: 'approvals:chains.moneyNoAutoApprove' }]);
  });
});

describe('order of the paths (G10)', () => {
  const chain = (id: string, priority: number, active = true, condition: Chain['condition'] = null): Chain =>
    ({ id, priority, active, condition, name: id, steps: [{ actor: 'ROLE', role_code: 'hr_admin', sla_days: 2, on_timeout: 'ESCALATE' }] }) as Chain;
  const cond = { field: 'request.amount', op: 'gt', value: 1 } as unknown as Chain['condition'];

  it('lists the paths in the order the engine tries them', () => {
    expect(chainOrder([chain('a', 1), chain('b', 300), chain('c', 20)]).map((c) => c.id)).toEqual(['b', 'c', 'a']);
  });

  it('swaps two published paths through a free number, never sharing one', () => {
    const chains = [chain('first', 200, true, cond), chain('second', 100, true, cond), chain('rest', 0)];
    expect(reorderPlan(chains, 'second', -1)).toEqual([
      { id: 'second', priority: 1 },
      { id: 'first', priority: 100 },
      { id: 'second', priority: 200 },
    ]);
    expect(reorderPlan(chains, 'first', -1)).toBeNull();
    expect(reorderPlan(chains, 'rest', 1)).toBeNull();
  });

  it('moves a draft first, so a published path never meets its own number', () => {
    const chains = [chain('published', 200), chain('draft', 100, false)];
    expect(reorderPlan(chains, 'draft', -1)).toEqual([
      { id: 'draft', priority: 200 },
      { id: 'published', priority: 100 },
    ]);
    expect(reorderPlan(chains, 'published', 1)).toEqual([
      { id: 'draft', priority: 200 },
      { id: 'published', priority: 100 },
    ]);
  });

  it('steps past a path with the same number', () => {
    const chains = [chain('published', 100), chain('draft', 100, false)];
    const order = chainOrder(chains).map((c) => c.id);
    const [top, bottom] = order as [string, string];
    expect(reorderPlan(chains, bottom, -1)).toEqual([{ id: bottom, priority: 101 }]);
    expect(reorderPlan(chains, top, 1)).toEqual([{ id: top, priority: 99 }]);
  });

  it('sends the saved path back with its new number only', () => {
    const saved = chain('a', 5, false, cond);
    expect(chainInputOf(saved, 7)).toEqual({ name: 'a', priority: 7, active: false, condition: cond, steps: saved.steps });
  });

  it('names the published paths a path without a condition hides', () => {
    const chains = [chain('special', 300, true, cond), chain('all', 200), chain('later', 100, true, cond), chain('draft', 50, false, cond)];
    expect(shadowedChains(chains)).toEqual(['later']);
    expect(shadowedChains([chain('special', 300, true, cond), chain('all', 200)])).toEqual([]);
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

describe('approvesWithoutPerson (T-0242 S3-10)', () => {
  const step = (actor: string, sla_days: number | string = 0, on_timeout = 'ESCALATE') =>
    ({ actor, sla_days, on_timeout }) as Parameters<typeof approvesWithoutPerson>[0][number];

  it('a step the system approves', () => {
    expect(approvesWithoutPerson([step('DIRECT_MANAGER'), step('AUTO_APPROVE')])).toBe(true);
  });

  it('not when a person decides: no time limit approves a request, and a stored one on the last step escalates', () => {
    expect(approvesWithoutPerson([step('ROLE', 2, 'AUTO_SKIP'), step('PERSON')])).toBe(false);
    expect(approvesWithoutPerson([step('ROLE', 3, 'AUTO_APPROVE')])).toBe(false);
    expect(approvesWithoutPerson([step('ROLE'), step('PERSON', '2', 'AUTO_SKIP')])).toBe(false);
    expect(approvesWithoutPerson([step('AUTO_REJECT')])).toBe(false);
    expect(approvesWithoutPerson([])).toBe(false);
  });
});

describe('what the time limit of a step may do (T-0236)', () => {
  const PASS = ['AUTO_SKIP', 'AUTO_APPROVE'] as const;
  const people = (...actors: string[]) => actors.map((actor) => ({ actor })) as Parameters<typeof noPersonAfter>[0];

  it('a step without a person after it is the last one, also before automatic steps', () => {
    expect(noPersonAfter(people('ROLE', 'PERSON'), 0)).toBe(false);
    expect(noPersonAfter(people('ROLE', 'PERSON'), 1)).toBe(true);
    expect(noPersonAfter(people('ROLE', 'AUTO_APPROVE', 'AUTO_REJECT'), 0)).toBe(true);
  });

  it.each([
    [{ code: 'loan' }, [], 'money'],
    [{ code: 'overtime_request' }, [], 'money'],
    [{ code: 'x', module: 'payroll' }, [], 'money'],
    [{ code: 'attendance_review' }, [], 'person'],
    [{ code: 'discipline_penalty' }, [], 'person'],
    [{ code: 'violation_report', module: 'discipline' }, [], 'person'],
    [{ code: 'general' }, [{ field_type: 'AMOUNT' }], 'amount'],
  ] as const)('%o passes no step by silence', (type, fields, why) => {
    const rules = stepRules(type, fields);
    for (const last of [true, false]) {
      for (const choice of PASS) expect(silenceRefused(choice, last, rules)).toBe(why);
      expect(timeoutChoices(rules, last)).toEqual(['ESCALATE', 'DELEGATE', 'REASSIGN']);
    }
  });

  it('a free type: only the last step is refused; handing on is allowed everywhere', () => {
    const rules = stepRules({ code: 'general' }, [{ field_type: 'NUMBER' }]);
    expect(timeoutChoices(rules, false)).toEqual(['ESCALATE', 'AUTO_SKIP', 'DELEGATE', 'REASSIGN', 'AUTO_APPROVE']);
    expect(timeoutChoices(rules, true)).toEqual(['ESCALATE', 'DELEGATE', 'REASSIGN']);
    expect(silenceRefused('AUTO_SKIP', true, rules)).toBe('last');
    expect(silenceRefused('REASSIGN', true, rules)).toBeNull();
  });

  it('only a resignation refuses an automatic rejection', () => {
    expect(stepRules({ code: 'resignation' })).toMatchObject({ person: true, rejects: true });
    expect(stepRules({ code: 'attendance_review' })).toMatchObject({ person: true, rejects: false });
    expect(stepRules({ code: 'violation_report' })).toMatchObject({ person: true, rejects: false });
    // An amount in the form still lets the system approve a step.
    expect(stepRules({ code: 'general' }, [{ field_type: 'AMOUNT' }])).toMatchObject({ person: false, rejects: false });
  });
});

describe('copy, removal and actions after the approval of a path (T-0236)', () => {
  const path = (id: string, priority: number, active = true, condition: unknown = null) => ({ id, priority, active, condition }) as Chain;

  it('a path that is published takes the nearest free place when its own is held', () => {
    const copy = path('copy', 200, false);
    expect(freePlace([path('a', 210), copy], copy)).toBe(200);
    expect(freePlace([path('a', 200), path('b', 199), copy], copy)).toBe(198);
    expect(freePlace([path('a', 0), path('copy', 0, false)], path('copy', 0, false))).toBe(1);
    // A draft holds no place.
    expect(freePlace([path('a', 200, false), copy], copy)).toBe(200);
  });

  it('names the paths that get no request once a path without a condition is published before them', () => {
    const ids = (chains: Chain[], chain: Chain | null, place: number) => pathsLeftWithout(chains, chain, place).map((one) => one.id);
    const copy = path('copy', 0, false);
    expect(ids([path('a', 0), path('draft', 0, false), copy], copy, 1)).toEqual(['a']);
    // Another path without a condition stands before it: nothing changes for the others.
    expect(ids([path('a', 100), path('b', 50, true, {}), copy], copy, 99)).toEqual([]);
    expect(ids([path('a', 100, true, {}), path('b', 50, true, {})], null, 110)).toEqual(['a', 'b']);
  });

  it('only the last published path without a condition is kept', () => {
    const last = path('a', 100);
    expect(isLastFallback([last, path('b', 200, true, {}), path('c', 90, false)], last)).toBe(true);
    expect(isLastFallback([last, path('b', 90)], last)).toBe(false);
    expect(isLastFallback([path('a', 1, false)], path('a', 1, false))).toBe(false);
  });

  it('an action needs what it does and who gets it, and its text has a limit', () => {
    expect(validateAction(newAction())).toEqual({ kind: 'approvals:chains.after.needKind', to: 'approvals:chains.after.needTo' });
    const whole = { ...newAction(), kind: 'NOTICE' as const, manager: true };
    expect(validateAction({ ...whole, text_ar: ` ${'😀'.repeat(500)} ` })).toEqual({});
    expect(validateAction({ ...whole, text_en: 'a'.repeat(501) })).toEqual({ text_en: 'approvals:chains.after.textTooLong' });
    expect(toAfterAction({ ...whole, text_ar: '  ', text_en: ' Hello ' })).toMatchObject({ kind: 'NOTICE', to: { manager: true, requester: false }, text_ar: null, text_en: 'Hello' });
  });

  it('finds the action and the field a refusal names', () => {
    expect(actionErrorPath('after_actions[2].to.membership_ids[0]')).toEqual({ index: 2, field: 'to' });
    expect(actionErrorPath('after_actions[0].text_en')).toEqual({ index: 0, field: 'text_en' });
    expect(actionErrorPath('after_actions')).toBeNull();
  });
});
