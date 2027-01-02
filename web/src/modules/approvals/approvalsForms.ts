import { daysBetween } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { type ActionErrors, type ActionValues, actionValues, toAfterAction, validateAction } from './afterActions';
import type {
  Chain,
  ChainInput,
  Facts,
  OnTimeout,
  RequestType,
  RequestTypeInput,
  StepActor,
  StepRules,
  StepSpec,
  SubmitMode,
} from './approvalsTypes';
import { FREE_STEPS, MAX_MANAGER_LEVEL, actorChoices, asApiObject, isAutomaticActor, noPersonAfter, timeoutInForce } from './approvalsTypes';

/**
 * Form models and checks for the approvals screens. They mirror the server's rules (T-0113:
 * `config.rs`, `chain.rs`, `condition.rs`) so most mistakes are caught before saving; the server
 * still checks everything and its field errors are mapped back with `serverFieldErrors`.
 */

export const NAME_MAX = 200;
export const COMMENT_MAX = 2000;
export const MAX_STEPS = 20;
export const MAX_SLA_DAYS = 90;
export const MAX_PRIORITY = 10_000;
export const MAX_DELEGATION_DAYS = 366;
export const MAX_FACTS = 50;
export const MAX_FACT_TEXT = 200;

const CODE_PATTERN = /^[a-z][a-z0-9_.]{0,62}$/;
const FACT_KEY_PATTERN = /^[a-z][a-z0-9_]{0,62}$/;
const FIELD_PATTERN = /^(request|employee)\.[a-z][a-z0-9_]{0,62}$/;
/** A step of a task rule may also ask about the answers of the step before it (T-0199). */
const FIELD_PATTERN_WITH_RESULT = /^(request|employee|result)\.[a-z][a-z0-9_]{0,62}$/;
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const INTEGER_PATTERN = /^-?[0-9]{1,15}$/;

const REQUIRED = 'approvals:form.required';
const TOO_LONG = 'approvals:form.tooLong';
const INVALID = 'approvals:form.invalid';

export type Errors<K extends string> = Partial<Record<K, string>>;

export function isUuid(value: string): boolean {
  return UUID_PATTERN.test(value.trim());
}

/**
 * A short, readable reference for a record id (no request numbers in the API yet). The LAST 8 hex
 * digits: time-ordered ids (UUIDv7) share their first digits for records made close together.
 */
export function shortRef(id: string): string {
  return `#${id.replace(/-/g, '').slice(-8).toUpperCase()}`;
}

export function nameError(value: string): string | undefined {
  const text = value.trim();
  if (!text) return REQUIRED;
  if (text.length > NAME_MAX) return TOO_LONG;
  return undefined;
}

// ---------------------------------------------------------------------------------------------
// Fact values (submit facts, condition values): integer | true/false | text.

/** Typed text → a fact scalar: whole numbers become integers, `true`/`false` booleans, else text. */
export function parseScalar(raw: string): string | number | boolean {
  const text = toLatinDigits(raw.trim());
  if (INTEGER_PATTERN.test(text)) return Number(text);
  if (text === 'true') return true;
  if (text === 'false') return false;
  return raw.trim();
}

export function formatScalar(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

export interface FactRow {
  name: string;
  value: string;
}

export type FactRowErrors = Array<{ name?: string; value?: string }>;

export function factsToRows(facts: Record<string, unknown> | null | undefined): FactRow[] {
  return Object.entries(facts ?? {}).map(([name, value]) => ({ name, value: formatScalar(value) }));
}

/** Rows → facts (empty rows dropped) and per-row errors. */
export function rowsToFacts(rows: readonly FactRow[]): { facts: Facts; errors: FactRowErrors; hasErrors: boolean } {
  const facts: Facts = {};
  const errors: FactRowErrors = rows.map(() => ({}));
  const seen = new Set<string>();
  let hasErrors = false;
  rows.forEach((row, index) => {
    const name = row.name.trim();
    const value = row.value.trim();
    if (!name && !value) return;
    const error = errors[index]!;
    if (!FACT_KEY_PATTERN.test(name)) error.name = 'approvals:submit.factNameInvalid';
    else if (seen.has(name)) error.name = 'approvals:submit.factDuplicate';
    if (!value) error.value = REQUIRED;
    else if (value.length > MAX_FACT_TEXT) error.value = TOO_LONG;
    if (error.name || error.value) {
      hasErrors = true;
      return;
    }
    seen.add(name);
    facts[name] = parseScalar(value);
  });
  return { facts, errors, hasErrors };
}

export function commentError(comment: string, required: boolean): string | undefined {
  const text = comment.trim();
  if (required && !text) return REQUIRED;
  if (text.length > COMMENT_MAX) return 'approvals:form.commentTooLong';
  return undefined;
}

// ---------------------------------------------------------------------------------------------
// Request types.

export interface TypeValues {
  code: string;
  name_ar: string;
  name_en: string;
  submit_mode: SubmitMode;
  enabled: boolean;
}
export type TypeErrors = Errors<'code' | 'name_ar' | 'name_en' | 'submit_mode'>;

export function typeValues(type: RequestType | null): TypeValues {
  return type
    ? { code: type.code, name_ar: type.name_ar, name_en: type.name_en, submit_mode: type.submit_mode, enabled: type.enabled }
    : { code: '', name_ar: '', name_en: '', submit_mode: 'SELF', enabled: true };
}

export function validateType(values: TypeValues, isNew: boolean): TypeErrors {
  const errors: TypeErrors = {};
  if (isNew) {
    const code = values.code.trim();
    if (!code) errors.code = REQUIRED;
    else if (!CODE_PATTERN.test(code)) errors.code = 'approvals:types.codeInvalid';
  }
  const ar = nameError(values.name_ar);
  if (ar) errors.name_ar = ar;
  const en = nameError(values.name_en);
  if (en) errors.name_en = en;
  return errors;
}

export function toTypeInput(values: TypeValues): RequestTypeInput {
  return {
    code: values.code.trim(),
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    submit_mode: values.submit_mode,
    enabled: values.enabled,
  };
}

// ---------------------------------------------------------------------------------------------
// Chain conditions: the editor handles ONE level (all AND or all OR) of `{field, op, value}` rows
// (ux/05-approvals.md §2). A deeper condition from the API is kept as-is and shown read-only.

export const CONDITION_OPS = ['eq', 'ne', 'gt', 'gte', 'lt', 'lte', 'in', 'not_in', 'is_set', 'is_not_set'] as const;
/** Operators of a fact that holds several records at once (his groups, the departments above him). */
export const LIST_FACT_OPS = ['has_any', 'has_none'] as const;
export type ConditionOp = (typeof CONDITION_OPS)[number] | (typeof LIST_FACT_OPS)[number];
const LIST_OPS: ReadonlySet<ConditionOp> = new Set(['in', 'not_in', ...LIST_FACT_OPS]);
const NO_VALUE_OPS: ReadonlySet<ConditionOp> = new Set(['is_set', 'is_not_set']);
const ORDER_OPS: ReadonlySet<ConditionOp> = new Set(['gt', 'gte', 'lt', 'lte']);

export function opTakesValue(op: ConditionOp): boolean {
  return !NO_VALUE_OPS.has(op);
}

/** The operator takes several values (`value` holds them joined by commas). */
export function opTakesList(op: ConditionOp): boolean {
  return LIST_OPS.has(op);
}

export function listValues(value: string): string[] {
  return value.split(/[,،]/).map((part) => part.trim()).filter(Boolean);
}

export interface ConditionRow {
  field: string;
  op: ConditionOp;
  value: string;
  /** The value is text although it may look like a number or true / false (the code "101" of a violation). */
  text?: true;
}

export type ConditionModel =
  | { kind: 'simple'; join: 'all' | 'any'; rows: ConditionRow[] }
  /** Nested groups the simple editor can't show: kept unchanged unless the user replaces it. */
  | { kind: 'complex'; raw: Record<string, unknown> };

type Leaf = { field: string; op: string; value?: unknown };

function isLeaf(value: unknown): value is Leaf {
  return !!value && typeof value === 'object' && typeof (value as Leaf).field === 'string' && typeof (value as Leaf).op === 'string';
}

/** `lists`: also the operators of a fact that holds several records (only the path editor knows them). */
function leafToRow(leaf: Leaf, lists: boolean): ConditionRow | null {
  const ops: readonly string[] = lists ? [...CONDITION_OPS, ...LIST_FACT_OPS] : CONDITION_OPS;
  if (!ops.includes(leaf.op)) return null;
  const op = leaf.op as ConditionOp;
  if (NO_VALUE_OPS.has(op)) return { field: leaf.field, op, value: '' };
  const values: unknown[] = Array.isArray(leaf.value) ? leaf.value : [leaf.value];
  // A comma inside one value of a list would read as two values: kept as it is instead.
  if (Array.isArray(leaf.value) && values.some((value) => typeof value === 'string' && /[,،]/.test(value))) return null;
  const row: ConditionRow = { field: leaf.field, op, value: values.map(formatScalar).join(', ') };
  if (values.some((value) => typeof value === 'string' && typeof parseScalar(value) !== 'string')) row.text = true;
  return row;
}

/** API condition (or null) → editor model. */
export function conditionModel(condition: Record<string, unknown> | null | undefined, { lists = false }: { lists?: boolean } = {}): ConditionModel {
  if (!condition) return { kind: 'simple', join: 'all', rows: [] };
  if (isLeaf(condition)) {
    const row = leafToRow(condition, lists);
    return row ? { kind: 'simple', join: 'all', rows: [row] } : { kind: 'complex', raw: condition };
  }
  const keys = Object.keys(condition);
  const join = keys.length === 1 && (keys[0] === 'all' || keys[0] === 'any') ? (keys[0] as 'all' | 'any') : null;
  const items = join ? (condition[join] as unknown) : null;
  if (join && Array.isArray(items) && items.every(isLeaf)) {
    const rows = items.map((item) => leafToRow(item, lists));
    if (rows.every((row): row is ConditionRow => row !== null)) return { kind: 'simple', join, rows };
  }
  return { kind: 'complex', raw: condition };
}

export type ConditionRowErrors = Array<{ field?: string; op?: string; value?: string }>;

function rowValue(row: ConditionRow): { value?: unknown; error?: string } {
  if (NO_VALUE_OPS.has(row.op)) return {};
  const text = row.value.trim();
  if (!text) return { error: REQUIRED };
  const scalar = (part: string) => (row.text ? part : parseScalar(part));
  if (LIST_OPS.has(row.op)) {
    const parts = listValues(text);
    if (parts.length === 0) return { error: REQUIRED };
    if (parts.length > 100 || parts.some((part) => part.length > MAX_FACT_TEXT)) return { error: INVALID };
    return { value: parts.map(scalar) };
  }
  if (text.length > MAX_FACT_TEXT) return { error: TOO_LONG };
  const value = scalar(text);
  if (ORDER_OPS.has(row.op) && typeof value === 'boolean') return { error: 'approvals:chains.valueNumber' };
  return { value };
}

const rowKey = ({ field, op, value, text }: ConditionRow) => JSON.stringify([field, op, value, text ?? false]);

/** The stored leaves by the row each one reads as: a row nobody touched is sent back exactly as it was stored. */
function savedLeaves(saved: Record<string, unknown> | null | undefined): { model: ConditionModel; leaves: ReadonlyMap<string, Leaf> } | null {
  const model = saved ? conditionModel(saved, { lists: true }) : null;
  if (!saved || model?.kind !== 'simple') return null;
  const items = isLeaf(saved) ? [saved] : (saved[model.join] as Leaf[]);
  return { model, leaves: new Map(model.rows.map((row, index) => [rowKey(row), items[index]!])) };
}

/**
 * Editor model → API condition (null = no condition) with per-row errors. `saved`: the stored condition this editor
 * opened; unchanged it goes back as it was, in its stored form (the server judges only a changed one).
 */
export function toCondition(
  model: ConditionModel,
  { withResult = false, saved }: { withResult?: boolean; saved?: Record<string, unknown> | null } = {},
): {
  condition: Record<string, unknown> | null;
  errors: ConditionRowErrors;
  hasErrors: boolean;
} {
  if (model.kind === 'complex') return { condition: model.raw, errors: [], hasErrors: false };
  const stored = savedLeaves(saved);
  if (
    stored?.model.kind === 'simple' &&
    (stored.model.join === model.join || model.rows.length === 1) &&
    JSON.stringify(stored.model.rows.map(rowKey)) === JSON.stringify(model.rows.map(rowKey))
  ) {
    return { condition: saved!, errors: model.rows.map(() => ({})), hasErrors: false };
  }
  let hasErrors = false;
  const leaves: Leaf[] = [];
  const errors: ConditionRowErrors = model.rows.map((row) => {
    const kept = stored?.leaves.get(rowKey(row));
    if (kept) {
      leaves.push(kept);
      return {};
    }
    const error: { field?: string; value?: string } = {};
    const field = row.field.trim();
    if (!(withResult ? FIELD_PATTERN_WITH_RESULT : FIELD_PATTERN).test(field)) error.field = field ? 'approvals:chains.fieldInvalid' : REQUIRED;
    const { value, error: valueError } = rowValue(row);
    if (valueError) error.value = valueError;
    if (error.field || error.value) hasErrors = true;
    else leaves.push(NO_VALUE_OPS.has(row.op) ? { field, op: row.op } : { field, op: row.op, value });
    return error;
  });
  if (hasErrors || leaves.length === 0) return { condition: null, errors, hasErrors };
  return { condition: { [model.join]: leaves }, errors, hasErrors };
}

// ---------------------------------------------------------------------------------------------
// Chain steps.

export interface StepValues {
  actor: StepActor;
  membership_id: string;
  role_code: string;
  manager_level: string;
  sla_days: string;
  on_timeout: OnTimeout;
  /** `on_timeout` REASSIGN: who takes the step when its days are over. */
  reassign_to: string;
  /** No approver found: to the HR admin (default) or skip the step (never the last one). */
  if_no_actor: 'ESCALATE' | 'SKIP';
}
export type StepErrors = Errors<'actor' | 'membership_id' | 'role_code' | 'manager_level' | 'sla_days' | 'on_timeout' | 'reassign_to' | 'if_no_actor'>;

export function newStep(): StepValues {
  return {
    actor: 'DIRECT_MANAGER',
    membership_id: '',
    role_code: '',
    manager_level: '1',
    sla_days: '2',
    on_timeout: 'ESCALATE',
    reassign_to: '',
    if_no_actor: 'ESCALATE',
  };
}

export function stepValues(step: StepSpec): StepValues {
  return {
    actor: step.actor,
    membership_id: step.membership_id ?? '',
    role_code: step.role_code ?? '',
    manager_level: String(step.manager_level ?? 1),
    sla_days: String(step.sla_days),
    on_timeout: step.on_timeout,
    reassign_to: step.reassign_to_membership_id ?? '',
    if_no_actor: step.if_no_actor === 'SKIP' ? 'SKIP' : 'ESCALATE',
  };
}

function intIn(text: string, min: number, max: number): number | null {
  const latin = toLatinDigits(text.trim());
  if (!/^[0-9]{1,6}$/.test(latin)) return null;
  const value = Number(latin);
  return value >= min && value <= max ? value : null;
}

const ROLE_PATTERN = /^[a-z][a-z0-9_.]{0,62}$/;

/** Why the system may not decide a step of the type. */
export const actorRefused = (rules: StepRules): string => (rules.silence === 'money' ? 'approvals:chains.moneyNoAutoApprove' : 'approvals:chains.personDecides');

/** `rules`: what the steps of the type may not say (money and the like). */
export function validateStep(step: StepValues, { rules = FREE_STEPS }: { rules?: StepRules } = {}): StepErrors {
  const errors: StepErrors = {};
  // The system decides at once: nothing else to fill in (the screen hides the time limit and the rules).
  if (isAutomaticActor(step.actor)) {
    if (!actorChoices(rules).includes(step.actor)) errors.actor = actorRefused(rules);
    return errors;
  }
  if (step.actor === 'PERSON') {
    if (!step.membership_id.trim()) errors.membership_id = REQUIRED;
    else if (!isUuid(step.membership_id)) errors.membership_id = 'approvals:picker.uuidInvalid';
  }
  if (step.actor === 'ROLE') {
    if (!step.role_code.trim()) errors.role_code = REQUIRED;
    else if (!ROLE_PATTERN.test(step.role_code.trim())) errors.role_code = 'approvals:picker.roleInvalid';
  }
  if (step.actor === 'DIRECT_MANAGER' && intIn(step.manager_level, 1, MAX_MANAGER_LEVEL) === null) errors.manager_level = INVALID;
  if (intIn(step.sla_days, 0, MAX_SLA_DAYS) === null) errors.sla_days = 'approvals:chains.slaInvalid';
  if (step.on_timeout === 'REASSIGN') {
    if (!step.reassign_to.trim()) errors.reassign_to = REQUIRED;
    else if (!isUuid(step.reassign_to)) errors.reassign_to = 'approvals:picker.uuidInvalid';
    if (!errors.sla_days && intIn(step.sla_days, 1, MAX_SLA_DAYS) === null) errors.sla_days = 'approvals:chains.reassignNeedsDays';
  }
  return errors;
}

/**
 * Only the fields that belong to the actor are sent (the server refuses the others). A time limit that no longer stands
 * on this step is sent as what the server does instead; the form says so at the step. `last`: `noPersonAfter`.
 */
export function toStepSpec(step: StepValues, { last = false, rules = FREE_STEPS }: { last?: boolean; rules?: StepRules } = {}): StepSpec {
  // A step the system decides names nobody, never waits and has no "if nobody" rule (server: NOT_FOR_AUTOMATIC_STEP).
  if (isAutomaticActor(step.actor)) return { actor: step.actor, sla_days: 0, on_timeout: 'ESCALATE' };
  const spec: StepSpec = {
    actor: step.actor,
    sla_days: intIn(step.sla_days, 0, MAX_SLA_DAYS) ?? 0,
    on_timeout: timeoutInForce(step.on_timeout, last, rules),
  };
  if (step.actor === 'PERSON') spec.membership_id = step.membership_id.trim().toLowerCase();
  if (step.actor === 'ROLE') spec.role_code = step.role_code.trim();
  if (step.actor === 'DIRECT_MANAGER') spec.manager_level = intIn(step.manager_level, 1, MAX_MANAGER_LEVEL) ?? 1;
  if (step.on_timeout === 'REASSIGN') spec.reassign_to_membership_id = step.reassign_to.trim().toLowerCase();
  // ESCALATE is the default: sent only when the step says SKIP.
  if (step.if_no_actor === 'SKIP') spec.if_no_actor = 'SKIP';
  return spec;
}

/** Takes the item at `from` out and puts it at `to` (dropped there with the mouse). */
export function placeItem<T>(items: readonly T[], from: number, to: number): T[] {
  const next = [...items];
  const [moved] = next.splice(from, 1);
  if (moved !== undefined) next.splice(to, 0, moved);
  return next;
}

/** Moves the item at `from` by `delta` (−1 earlier, +1 later); out of range → unchanged. */
export function moveItem<T>(items: readonly T[], from: number, delta: -1 | 1): T[] {
  const to = from + delta;
  if (to < 0 || to >= items.length) return [...items];
  const next = [...items];
  [next[from], next[to]] = [next[to]!, next[from]!];
  return next;
}

// ---------------------------------------------------------------------------------------------
// Chains.

export interface ChainValues {
  name: string;
  priority: string;
  active: boolean;
  condition: ConditionModel;
  steps: StepValues[];
  actions: ActionValues[];
}

export interface ChainErrors {
  name?: string;
  priority?: string;
  steps?: string;
  conditionRows: ConditionRowErrors;
  stepErrors: StepErrors[];
  actionErrors: ActionErrors[];
}

/** New chains default to a priority above every existing one, so they are tried first. */
export function chainValues(chain: Chain | null, existing: readonly Chain[] = []): ChainValues {
  if (chain) {
    return {
      name: chain.name,
      priority: String(chain.priority),
      active: chain.active,
      condition: conditionModel(chain.condition as Record<string, unknown> | null, { lists: true }),
      steps: chain.steps.map(stepValues),
      actions: chain.after_actions.map(actionValues),
    };
  }
  const top = existing.reduce((max, c) => Math.max(max, c.priority), 0);
  return {
    name: '',
    priority: String(existing.length === 0 ? 100 : Math.min(top + 10, MAX_PRIORITY)),
    active: true,
    condition: { kind: 'simple', join: 'all', rows: [] },
    steps: [newStep()],
    actions: [],
  };
}

/** The paths in the order the engine tries them: highest priority first; the first active one that matches applies. */
export function chainOrder<C extends Pick<Chain, 'priority'>>(chains: readonly C[]): C[] {
  return [...chains].sort((a, b) => b.priority - a.priority);
}

export interface PriorityChange {
  id: string;
  priority: number;
}

/**
 * Moving a path one place earlier (−1) or later (+1) in the order, as the saves to send one after the
 * other. The order is the priority number underneath (the screen never asks for it). Two active paths of a
 * type may not share a number, so a swap of two active paths first parks one of them on a free number.
 * `null`: the path cannot move (first / last, or no free number).
 */
export function reorderPlan(chains: readonly Chain[], id: string, delta: -1 | 1): PriorityChange[] | null {
  const list = chainOrder(chains);
  const from = list.findIndex((chain) => chain.id === id);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= list.length) return null;
  const moving = list[from]!;
  const other = list[to]!;
  const taken = new Set(chains.filter((chain) => chain.active).map((chain) => chain.priority));
  if (moving.priority === other.priority) {
    // Same number (one of them is a draft): step just past the other one.
    const target = other.priority - delta;
    if (target < 0 || target > MAX_PRIORITY || (moving.active && taken.has(target))) return null;
    return [{ id: moving.id, priority: target }];
  }
  if (moving.active && other.active) {
    let free = -1;
    for (let candidate = 0; candidate <= MAX_PRIORITY && free < 0; candidate += 1) if (!taken.has(candidate)) free = candidate;
    if (free < 0) return null;
    return [
      { id: moving.id, priority: free },
      { id: other.id, priority: moving.priority },
      { id: moving.id, priority: other.priority },
    ];
  }
  // A draft never clashes: it takes its new number first.
  const swap = [
    { id: moving.id, priority: other.priority },
    { id: other.id, priority: moving.priority },
  ];
  return moving.active ? swap.reverse() : swap;
}

/** A saved path sent back with only its place changed, and a time limit that no longer stands: the server refuses that one. */
export function chainInputOf(chain: Chain, priority: number, rules: StepRules = FREE_STEPS): ChainInput {
  const steps = chain.steps.map((step, index) => ({ ...step, on_timeout: timeoutInForce(step.on_timeout, noPersonAfter(chain.steps, index), rules) }));
  return { name: chain.name, priority, active: chain.active, condition: chain.condition ?? null, steps };
}

/**
 * The place number a stored path is published with. Two active paths may not share one, and a copy has the number of the
 * path it was made from: then the nearest free one after it, else before it.
 */
export function freePlace(chains: readonly Chain[], chain: Chain): number {
  const taken = new Set(chains.filter((other) => other.active && other.id !== chain.id).map((other) => other.priority));
  if (!taken.has(chain.priority)) return chain.priority;
  for (let place = chain.priority - 1; place >= 0; place -= 1) if (!taken.has(place)) return place;
  for (let place = chain.priority + 1; place <= MAX_PRIORITY; place += 1) if (!taken.has(place)) return place;
  return chain.priority;
}

/** The active paths that get no new request once `chain` (null: a new path) is published without a condition at `place`. */
export function pathsLeftWithout(chains: readonly Chain[], chain: Chain | null, place: number): Chain[] {
  const active = chainOrder(chains).filter((other) => other.active && other.id !== chain?.id);
  const firstCatchAll = active.find((other) => !other.condition);
  // Behind another path without a condition it takes nothing itself.
  if (firstCatchAll && firstCatchAll.priority > place) return [];
  return active.filter((other) => other.priority < place);
}

/** The only active path without a condition: the server keeps it, or a request that fits no other would have no path. */
export function isLastFallback(chains: readonly Chain[], chain: Chain): boolean {
  return chain.active && !chain.condition && !chains.some((other) => other.id !== chain.id && other.active && !other.condition);
}

/** An active path without a condition catches every request: active paths after it never apply. */
export function shadowedChains(chains: readonly Chain[]): string[] {
  const active = chainOrder(chains).filter((chain) => chain.active);
  const catchAll = active.findIndex((chain) => !chain.condition);
  return catchAll < 0 ? [] : active.slice(catchAll + 1).map((chain) => chain.id);
}

export function chainHasErrors(errors: ChainErrors): boolean {
  return (
    !!errors.name ||
    !!errors.priority ||
    !!errors.steps ||
    errors.conditionRows.some((row) => row.field || row.op || row.value) ||
    errors.stepErrors.some((step) => Object.values(step).some(Boolean)) ||
    errors.actionErrors.some((action) => Object.values(action).some(Boolean))
  );
}

/** `saved`: the stored path that is edited; what is unchanged in its condition is sent back as stored. */
export function validateChain(values: ChainValues, { rules = FREE_STEPS, saved }: { rules?: StepRules; saved?: Chain | null } = {}): { errors: ChainErrors; input: ChainInput | null } {
  const errors: ChainErrors = { conditionRows: [], stepErrors: [], actionErrors: [] };
  const name = nameError(values.name);
  if (name) errors.name = name;
  const priority = intIn(values.priority, 0, MAX_PRIORITY);
  if (priority === null) errors.priority = 'approvals:chains.priorityInvalid';
  if (values.steps.length === 0) errors.steps = 'approvals:chains.needStep';
  else if (values.steps.length > MAX_STEPS) errors.steps = 'approvals:chains.tooManySteps';
  const condition = toCondition(values.condition, { saved: saved?.condition });
  errors.conditionRows = condition.errors;
  errors.stepErrors = values.steps.map((step) => validateStep(step, { rules }));
  errors.actionErrors = values.actions.map(validateAction);
  if (chainHasErrors(errors) || priority === null) return { errors, input: null };
  const actions = values.actions.map(toAfterAction);
  // Left out = the path keeps those it has, also one that names somebody who has left since.
  const sameActions = JSON.stringify(actions) === JSON.stringify((saved?.after_actions ?? []).map(actionValues).map(toAfterAction));
  return {
    errors,
    input: {
      name: values.name.trim(),
      priority,
      active: values.active,
      condition: condition.condition ? asApiObject(condition.condition) : null,
      steps: values.steps.map((step, index) => toStepSpec(step, { last: noPersonAfter(values.steps, index), rules })),
      ...(sameActions ? {} : { after_actions: actions }),
    },
  };
}

// ---------------------------------------------------------------------------------------------
// Delegations.

export interface DelegationValues {
  to_membership_id: string;
  request_type_id: string;
  starts_on: string;
  ends_on: string;
}
export type DelegationErrors = Errors<keyof DelegationValues>;

export function validateDelegation(values: DelegationValues, me: string | null): DelegationErrors {
  const errors: DelegationErrors = {};
  const to = values.to_membership_id.trim();
  if (!to) errors.to_membership_id = REQUIRED;
  else if (!isUuid(to)) errors.to_membership_id = 'approvals:picker.uuidInvalid';
  else if (me && to.toLowerCase() === me.toLowerCase()) errors.to_membership_id = 'approvals:delegations.sameAsFrom';
  if (!values.starts_on) errors.starts_on = REQUIRED;
  if (!values.ends_on) errors.ends_on = REQUIRED;
  if (values.starts_on && values.ends_on) {
    const days = daysBetween(values.starts_on, values.ends_on);
    if (days < 0) errors.ends_on = 'approvals:delegations.endBeforeStart';
    else if (days > MAX_DELEGATION_DAYS) errors.ends_on = 'approvals:delegations.tooLong';
  }
  return errors;
}

// ---------------------------------------------------------------------------------------------
// Server field errors → form errors.

const SERVER_CODES: Record<string, string> = {
  REQUIRED,
  EMPTY: REQUIRED,
  TOO_LONG,
  DUPLICATE: 'approvals:types.duplicate',
  NOT_FOUND: 'approvals:form.notFound',
  SAME_AS_FROM: 'approvals:delegations.sameAsFrom',
  NO_MATCHING_CHAIN: 'approvals:submit.noChain',
  SUBMIT_MODE_NOT_ALLOWED: 'approvals:submit.modeNotAllowed',
  FIELDS_DO_NOT_MATCH_ACTOR: 'approvals:chains.actorMismatch',
};

/** Server `details` → `{ field: message key }` for the fields a form shows (others are ignored). */
export function serverFieldErrors<F extends string>(
  details: ReadonlyArray<{ field: string; code: string }>,
  fields: readonly F[],
  overrides: Partial<Record<string, string>> = {},
): Errors<F> {
  const errors: Errors<F> = {};
  for (const { field, code } of details) {
    if (!(fields as readonly string[]).includes(field)) continue;
    errors[field as F] = overrides[`${field}:${code}`] ?? SERVER_CODES[code] ?? INVALID;
  }
  return errors;
}

/** `steps[2].role_code` → `{ index: 2, field: 'role_code' }`. */
export function stepErrorPath(field: string): { index: number; field: string } | null {
  const match = /^steps\[(\d+)\]\.([a-z_]+)$/.exec(field);
  return match ? { index: Number(match[1]), field: match[2]! } : null;
}

/** `condition.any[2].value` → `{ row: 2, part: 'value' }`; a condition of one leaf has no index. */
export function conditionErrorPath(field: string): { row: number; part: 'field' | 'op' | 'value' } | null {
  const match = /^condition(?:\.(?:all|any)\[(\d+)\])?\.(field|op|value)$/.exec(field);
  return match ? { row: Number(match[1] ?? 0), part: match[2] as 'field' | 'op' | 'value' } : null;
}
