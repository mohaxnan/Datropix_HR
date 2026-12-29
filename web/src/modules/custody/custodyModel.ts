import { addDays } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { formatSar, parseSar } from '@/modules/payroll/payrollModel';
import type {
  Asset,
  AssetCategory,
  AssetInput,
  AssetState,
  Assignment,
  AssignmentInput,
  Condition,
  CustodyRequestInput,
  CustodyStage,
  CustodyType,
  CustodyTypeInput,
  CustodyUndertaking,
  DisputeInput,
  DisputeReason,
  NumberKind,
  ReturnInput,
  TransferInput,
  UndertakingInput,
} from './custodyTypes';

/** Contract limits (T-0124 `AssetInput`, `AssignmentInput`, `ReturnInput`). */
export const CODE_MAX = 40;
export const NAME_MAX = 200;
export const SERIAL_MAX = 100;
export const NOTE_MAX = 500;
/** An assignment may be dated up to a year back. */
export const ASSIGN_BACK_DAYS = 365;
/** Limits of the requests, objections and accessories (T-0154 B2). */
export const REASON_MAX = 300;
export const REQUEST_AHEAD_DAYS = 366;
export const ACCESSORY_MAX = 60;
export const ACCESSORIES_MAX = 20;
export const TYPE_NAME_MAX = 100;
export const MONTHS_MAX = 120;
export const UNDERTAKING_MIN = 10;
export const UNDERTAKING_MAX = 2000;

/** Error = an i18n key of the `custody` namespace. */
export type Errors<K extends string> = Partial<Record<K, string>>;

const isCivil = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value);
const trimmed = (value: string) => value.trim();
const optional = (value: string) => (value.trim() === '' ? null : value.trim());

// ---- where things stand ------------------------------------------------------------------------

/** Where an item is. `status` alone reads maintenance and lost as written off. */
export function stateOf(asset: Asset): AssetState {
  return asset.state ?? asset.status;
}

/** What can be done with an item that is not with an employee: send it to maintenance, or bring it back (repaired, found). */
export function maintenanceOf(state: AssetState): 'send' | 'repaired' | 'found' | null {
  return state === 'AVAILABLE' ? 'send' : state === 'MAINTENANCE' ? 'repaired' : state === 'LOST' ? 'found' : null;
}

/** Where an assignment stands; worked out from the older fields for a server that does not send it. */
export function stageOf(item: Assignment): CustodyStage {
  if (item.stage) return item.stage;
  if (item.status !== 'OPEN') return item.status;
  return item.acknowledged ? 'HELD' : 'AWAITING_RECEIPT';
}

/** What to say after a return: where the item is now. */
export function returnedText(item: Assignment): 'done.lost' | 'done.damaged' | 'done.returned' {
  return item.condition_in === 'LOST' ? 'done.lost' : item.condition_in === 'DAMAGED' ? 'done.damaged' : 'done.returned';
}

export const isOpenStage = (stage: CustodyStage) => stage !== 'RETURNED' && stage !== 'CANCELLED' && stage !== 'SETTLED';

/** The usual time with the employee, as a proposal for the form: `months` after `from`, never past the end of a month. */
export function proposedReturn(from: string, months: number | null): string {
  if (months === null || !isCivil(from)) return '';
  const [year, month, day] = from.split('-').map(Number) as [number, number, number];
  const target = new Date(Date.UTC(year, month - 1 + months, 1));
  const last = new Date(Date.UTC(target.getUTCFullYear(), target.getUTCMonth() + 1, 0)).getUTCDate();
  return new Date(Date.UTC(target.getUTCFullYear(), target.getUTCMonth(), Math.min(day, last))).toISOString().slice(0, 10);
}

/** The type of an item: by its id, else the built-in type of its category. */
export function typeOfAsset(asset: Asset, types: readonly CustodyType[]): CustodyType | undefined {
  const id = asset.custody_type?.id;
  return types.find((type) => (id ? type.id === id : type.built_in && type.category === asset.category));
}

/** What stands in the "add" field of the accessories: a name of its own, once. */
export function addAccessory(list: readonly string[], typed: string): { list: string[]; error: string | null } {
  const name = typed.trim().replace(/\s+/g, ' ');
  if (!name) return { list: [...list], error: null };
  if (name.length > ACCESSORY_MAX) return { list: [...list], error: 'form.tooLong' };
  if (list.includes(name)) return { list: [...list], error: 'error.accessoryTwice' };
  if (list.length >= ACCESSORIES_MAX) return { list: [...list], error: 'error.accessoriesMany' };
  return { list: [...list, name], error: null };
}

// ---- asset -----------------------------------------------------------------------------------

export interface AssetFormValues {
  asset_code: string;
  category: AssetCategory | '';
  /** The company's type; '' = the built-in one of the category. */
  type_id: string;
  name: string;
  serial_number: string;
  value: string;
  note: string;
}

export const EMPTY_ASSET_FORM: AssetFormValues = { asset_code: '', category: '', type_id: '', name: '', serial_number: '', value: '', note: '' };

/** The form for an existing asset (the value back in SAR, without thousands separators). */
export function assetFormOf(asset: Asset): AssetFormValues {
  return {
    asset_code: asset.asset_code,
    category: asset.category,
    type_id: asset.custody_type?.id ?? '',
    name: asset.name,
    serial_number: asset.serial_number ?? '',
    value: asset.value === null ? '' : formatSar(asset.value).replace(/,/g, ''),
    note: asset.note ?? '',
  };
}

export function validateAsset(values: AssetFormValues): { errors: Errors<keyof AssetFormValues>; body: AssetInput | null } {
  const errors: Errors<keyof AssetFormValues> = {};
  const code = trimmed(values.asset_code);
  if (!code) errors.asset_code = 'form.required';
  else if (code.length > CODE_MAX) errors.asset_code = 'form.tooLong';
  if (!values.category) errors.category = 'form.required';
  const name = trimmed(values.name);
  if (!name) errors.name = 'form.required';
  else if (name.length > NAME_MAX) errors.name = 'form.tooLong';
  if (trimmed(values.serial_number).length > SERIAL_MAX) errors.serial_number = 'form.tooLong';
  let value: number | null = null;
  if (trimmed(values.value)) {
    value = parseSar(values.value);
    if (value === null) errors.value = 'damage.error.amount';
  }
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.category) return { errors, body: null };
  return {
    errors,
    body: {
      asset_code: code,
      category: values.category,
      name,
      serial_number: optional(values.serial_number),
      value,
      note: optional(values.note),
    },
  };
}

// ---- assign ----------------------------------------------------------------------------------

export interface AssignFormValues {
  employee_id: string;
  asset_id: string;
  assigned_on: string;
  condition: Condition;
  /** '' = no planned return. */
  expected_return_on: string;
  accessories: string[];
  signed_form: boolean;
  note: string;
}

export function validateAssign(
  values: AssignFormValues,
  today: string,
): { errors: Errors<keyof AssignFormValues>; body: AssignmentInput | null } {
  const errors: Errors<keyof AssignFormValues> = {};
  if (!values.employee_id) errors.employee_id = 'form.required';
  if (!values.asset_id) errors.asset_id = 'form.required';
  if (!isCivil(values.assigned_on)) errors.assigned_on = 'form.required';
  else if (values.assigned_on > today) errors.assigned_on = 'error.future';
  else if (values.assigned_on < addDays(today, -ASSIGN_BACK_DAYS)) errors.assigned_on = 'error.tooOld';
  if (values.condition === 'LOST') errors.condition = 'form.invalid';
  if (values.expected_return_on && values.expected_return_on < values.assigned_on) errors.expected_return_on = 'error.beforeAssigned';
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return {
    errors,
    body: {
      employee_id: values.employee_id,
      asset_id: values.asset_id,
      assigned_on: values.assigned_on,
      condition: values.condition,
      expected_return_on: values.expected_return_on || null,
      accessories: values.accessories,
      signed_form: values.signed_form,
      note: optional(values.note),
    },
  };
}

// ---- return ----------------------------------------------------------------------------------

export interface ReturnFormValues {
  returned_on: string;
  condition: Condition | '';
  accessories_missing: string[];
  note: string;
}

export function validateReturn(
  values: ReturnFormValues,
  { today, assignedOn }: { today: string; assignedOn: string },
): { errors: Errors<keyof ReturnFormValues>; body: ReturnInput | null } {
  const errors: Errors<keyof ReturnFormValues> = {};
  if (!isCivil(values.returned_on)) errors.returned_on = 'form.required';
  else if (values.returned_on > today) errors.returned_on = 'error.future';
  else if (values.returned_on < assignedOn) errors.returned_on = 'error.beforeAssigned';
  if (!values.condition) errors.condition = 'form.required';
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.condition) return { errors, body: null };
  return {
    errors,
    body: {
      returned_on: values.returned_on,
      condition: values.condition,
      accessories_missing: values.accessories_missing,
      note: optional(values.note),
    },
  };
}

// ---- transfer --------------------------------------------------------------------------------

export interface TransferFormValues {
  to_employee_id: string;
  transferred_on: string;
  condition: Condition | '';
  accessories_missing: string[];
  expected_return_on: string;
  note: string;
}

export function validateTransfer(
  values: TransferFormValues,
  { today, assignedOn }: { today: string; assignedOn: string },
): { errors: Errors<keyof TransferFormValues>; body: TransferInput | null } {
  const errors: Errors<keyof TransferFormValues> = {};
  if (!values.to_employee_id) errors.to_employee_id = 'form.required';
  if (!isCivil(values.transferred_on)) errors.transferred_on = 'form.required';
  else if (values.transferred_on > today) errors.transferred_on = 'error.future';
  else if (values.transferred_on < assignedOn) errors.transferred_on = 'error.beforeAssigned';
  if (!values.condition) errors.condition = 'form.required';
  if (values.expected_return_on && values.expected_return_on < values.transferred_on) errors.expected_return_on = 'error.beforeAssigned';
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.condition) return { errors, body: null };
  return {
    errors,
    body: {
      to_employee_id: values.to_employee_id,
      transferred_on: values.transferred_on,
      condition: values.condition,
      accessories_missing: values.accessories_missing,
      expected_return_on: values.expected_return_on || null,
      note: optional(values.note),
    },
  };
}

// ---- the employee's objection, HR's correction -------------------------------------------------

export interface DisputeFormValues {
  reason: DisputeReason | '';
  note: string;
}

export function validateDispute(values: DisputeFormValues): { errors: Errors<keyof DisputeFormValues>; body: DisputeInput | null } {
  const errors: Errors<keyof DisputeFormValues> = {};
  if (!values.reason) errors.reason = 'form.required';
  // "Another reason" without a word tells HR nothing.
  else if (values.reason === 'OTHER' && !trimmed(values.note)) errors.note = 'error.sayWhat';
  if (trimmed(values.note).length > REASON_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.reason) return { errors, body: null };
  return { errors, body: { reason: values.reason, note: optional(values.note) } };
}

// ---- a request -------------------------------------------------------------------------------

export interface RequestFormValues {
  type_id: string;
  wanted_on: string;
  expected_return_on: string;
  reason: string;
}

/** `assignmentId` = he gives this item back; otherwise he asks for an item of a type. */
export function validateRequest(
  values: RequestFormValues,
  { today, assignmentId }: { today: string; assignmentId?: string },
): { errors: Errors<keyof RequestFormValues>; body: CustodyRequestInput | null } {
  const errors: Errors<keyof RequestFormValues> = {};
  if (!assignmentId && !values.type_id) errors.type_id = 'form.required';
  if (!isCivil(values.wanted_on)) errors.wanted_on = 'form.required';
  else if (values.wanted_on < today) errors.wanted_on = 'error.past';
  else if (values.wanted_on > addDays(today, REQUEST_AHEAD_DAYS)) errors.wanted_on = 'error.tooFar';
  if (!assignmentId && values.expected_return_on && values.expected_return_on < values.wanted_on) errors.expected_return_on = 'error.beforeWanted';
  if (trimmed(values.reason).length > REASON_MAX) errors.reason = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  const common = { wanted_on: values.wanted_on, reason: optional(values.reason) };
  return {
    errors,
    body: assignmentId
      ? { kind: 'RETURN', assignment_id: assignmentId, ...common }
      : { kind: 'ISSUE', type_id: values.type_id, expected_return_on: values.expected_return_on || null, ...common },
  };
}

// ---- types and the undertaking ----------------------------------------------------------------

export interface TypeFormValues {
  category: AssetCategory | '';
  name_ar: string;
  name_en: string;
  number_kind: NumberKind;
  accessories: string[];
  /** '' = no usual time. */
  return_months: string;
  undertaking_required: boolean;
  active: boolean;
}

export function typeFormOf(type: CustodyType | null): TypeFormValues {
  return {
    category: type?.category ?? '',
    name_ar: type?.name_ar ?? '',
    name_en: type?.name_en ?? '',
    number_kind: type?.number_kind ?? 'SERIAL',
    accessories: type?.accessories ?? [],
    return_months: type?.return_months ? String(type.return_months) : '',
    undertaking_required: type?.undertaking_required ?? true,
    active: type?.active ?? true,
  };
}

export function validateType(values: TypeFormValues): {
  errors: Errors<keyof TypeFormValues>;
  body: (Required<CustodyTypeInput> & { active: boolean }) | null;
} {
  const errors: Errors<keyof TypeFormValues> = {};
  if (!values.category) errors.category = 'form.required';
  for (const key of ['name_ar', 'name_en'] as const) {
    if (!trimmed(values[key])) errors[key] = 'form.required';
    else if (trimmed(values[key]).length > TYPE_NAME_MAX) errors[key] = 'form.tooLong';
  }
  const typed = toLatinDigits(values.return_months).trim();
  const months = typed === '' ? null : /^\d{1,3}$/.test(typed) ? Number(typed) : 0;
  if (months !== null && (months < 1 || months > MONTHS_MAX)) errors.return_months = 'error.months';
  if (Object.keys(errors).length > 0 || !values.category) return { errors, body: null };
  return {
    errors,
    body: {
      category: values.category,
      name_ar: trimmed(values.name_ar),
      name_en: trimmed(values.name_en),
      number_kind: values.number_kind,
      accessories: values.accessories,
      return_months: months,
      undertaking_required: values.undertaking_required,
      active: values.active,
    },
  };
}

export type UndertakingFormValues = UndertakingInput;

/** Each text 10 to 2000 characters; a version without a change is not written. */
export function validateUndertaking(
  values: UndertakingFormValues,
  current: CustodyUndertaking,
): { errors: Errors<keyof UndertakingFormValues>; body: UndertakingInput | null } {
  const errors: Errors<keyof UndertakingFormValues> = {};
  const body = { text_ar: trimmed(values.text_ar), text_en: trimmed(values.text_en) };
  for (const key of ['text_ar', 'text_en'] as const) {
    if (body[key].length < UNDERTAKING_MIN || body[key].length > UNDERTAKING_MAX) errors[key] = 'error.undertakingLength';
  }
  if (Object.keys(errors).length === 0 && body.text_ar === trimmed(current.text_ar) && body.text_en === trimmed(current.text_en)) errors.text_ar = 'error.sameText';
  return Object.keys(errors).length > 0 ? { errors, body: null } : { errors, body };
}

// ---- refusals --------------------------------------------------------------------------------

/**
 * Refusals of the whole action, said in words beside the form (`refused.<key>`), by `field.code`: the record is not
 * what the screen shows any more, or somebody else must do it.
 */
const REFUSALS: Readonly<Record<string, string>> = {
  'employee_id.OWN_CUSTODY': 'own',
  'to_employee_id.OWN_CUSTODY': 'own',
  'status.NOT_OPEN': 'closed',
  'status.NOT_DISPUTED': 'notDisputed',
  'status.DISPUTED': 'disputed',
  'acknowledged.ALREADY_ACKNOWLEDGED': 'acknowledged',
  'request_id.NOT_APPROVED': 'requestGone',
  'status.NOT_WAITING': 'notWaiting',
  'assignment_id.ALREADY_REQUESTED': 'alreadyRequested',
  'employee_id.NOT_LINKED': 'notLinked',
  'outstanding.CUSTODY_OUTSTANDING': 'outstanding',
  'status.CANCELLED': 'closed',
  'status.NOT_RETURNED': 'notReturned',
  'status.LOST': 'lostNoPaper',
  'state.NOT_AVAILABLE': 'itemMoved',
  'state.NOT_IN_MAINTENANCE': 'itemMoved',
  'status.ASSIGNED': 'itemMoved',
  'status.RETIRED': 'itemMoved',
  // Damage cases (T-0154 B3).
  'outstanding.DAMAGE_CASE_OPEN': 'damageOpen',
  'assignment_id.NO_DAMAGE': 'noDamage',
  'assignment_id.CASE_EXISTS': 'caseExists',
  'status.ALREADY_DECIDED': 'decidedAlready',
  'status.NOT_CHARGED': 'chargeClosed',
  'status.OBJECTION_EXISTS': 'objectedAlready',
  'told_on.ALREADY_TOLD': 'toldAlready',
  'objection_deadline.OBJECTION_DEADLINE_PASSED': 'objectionLate',
  'status.OBJECTION_NOT_OPEN': 'objectionClosed',
  'status.OBJECTION_OPEN': 'objectionWaits',
  'status.DECIDER_CANNOT_ANSWER': 'decider',
  'amount.STALE': 'amountMoved',
  'amount.BELOW_DEDUCTED': 'belowDeducted',
};

export function refusalOf(details: ReadonlyArray<{ field: string; code: string }>): string | null {
  for (const { field, code } of details) {
    const key = REFUSALS[`${field}.${code}`];
    if (key) return key;
  }
  return null;
}

/** A server problem (field + code) → the form field and the message key. */
export function serverFieldError(detail: { field: string; code: string }): { field: string; key: string } | null {
  const KEYS: Record<string, string> = {
    DUPLICATE: 'error.duplicateCode',
    NOT_AVAILABLE: 'error.notAvailable',
    IN_THE_FUTURE: 'error.future',
    TOO_FAR_BACK: 'error.tooOld',
    BEFORE_ASSIGNED_ON: 'error.beforeAssigned',
    BEFORE_HIRE_DATE: 'error.beforeHire',
    TOO_LONG: 'form.tooLong',
    INVALID_LENGTH: 'form.tooLong',
    REQUIRED: 'form.required',
    INACTIVE: 'error.inactive',
    IN_THE_PAST: 'error.past',
    TOO_FAR_AHEAD: 'error.tooFar',
    BEFORE_WANTED_ON: 'error.beforeWanted',
    RETURN_INSTEAD: 'error.returnInstead',
    SAME_EMPLOYEE: 'error.sameEmployee',
    ARCHIVED: 'error.typeArchived',
    TOO_MANY: 'error.accessoriesMany',
    OUT_OF_RANGE: 'error.months',
    UNKNOWN: 'error.typeArchived',
    NOT_HANDED_OVER: 'error.notHandedOver',
    ABOVE_COST: 'damage.error.aboveCost',
    NOT_REDUCED: 'damage.error.notReduced',
    BEFORE_DECISION: 'damage.error.beforeDecision',
  };
  if (!detail.field || refusalOf([detail])) return null;
  if (detail.field === 'name_ar' && detail.code === 'DUPLICATE') return { field: 'name_ar', key: 'error.duplicateType' };
  if (detail.field === 'told_on' && detail.code === 'BEFORE_DECISION') return { field: 'told_on', key: 'damage.error.toldBeforeDecision' };
  if (detail.code === 'OUT_OF_RANGE' && ['estimated_cost', 'charge_amount', 'amount'].includes(detail.field)) return { field: detail.field, key: 'damage.error.amount' };
  return { field: detail.field, key: KEYS[detail.code] ?? 'form.invalid' };
}
