import { type ReactNode, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import type { AttachmentsSummary } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { toLatinDigits } from '@/lib/digits';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useMonthLabel } from '@/modules/time/timeUi';
import { sameName, takenAlready, takenLine } from './entryName';
import { EntryFilesField, hasFiles } from './EntryFiles';
import { EntryNameField } from './EntryNameField';
import { EntryNamesLink } from './EntryNamesLink';
import { EntryWayField, isOutside, useEntryWays } from './EntryWayField';
import { type EntryRefusal, entryRefusalOf, findSameEntry, newEntryKey } from './entryMonth';
import { ALL_WAYS } from './paySettings/items/additionWays';
import { UnpaidSalaryHint } from './payments/UnpaidSalaryHint';
import { callDelete, payrollApi } from './payrollApi';
import {
  EMPTY_ENTRY,
  type EntryErrors,
  type EntryValues,
  entryServerErrors,
  formatHours,
  formatSar,
  isOtherEntryCode,
  parseDays,
  parseOvertime,
  PRIOR_OVERPAYMENT,
  parseSar,
  reasonError,
  sarInputValue,
  validateEntry,
} from './payrollModel';
import {
  ENTRY_KINDS,
  type EntryKind,
  type EntryName,
  type EntrySource,
  type PayrollRun,
  type RunEntry,
  type RunEntryInput,
  type RunEntryUpdate,
} from './payrollTypes';
import { DrawerForm } from './run/SideDrawer';
import { useEntryNames } from './useEntryNames';
import { MAX_PEOPLE_AN_ENTRY, peopleAt } from './runSelectionModel';
import { entryText, useLineLabel } from './payrollUi';
import { useSheetOvertime } from './runAttendance';
import { useClearedErrors } from './useClearedErrors';
import { RiyalText, typed as asTyped } from './RiyalText';
import { type Unread, useUnread } from './unread';
import { usePayrollTranslation } from './usePayrollTranslation';
import { PERMISSION, usePermissions } from '@/lib/permissions';

/** A save whose answer never came: the item may be stored although the form says it failed. */
interface LostSave {
  run: PayrollRun;
  body: RunEntryInput;
  /** The entries that were there before: an equal one among them is not this save. */
  before: ReadonlySet<string>;
}

/** The entries in work days have no name of their own, only these codes. */
const isDaysCode = (code: string) => code === 'WORK_DAYS_ADDED' || code === 'WORK_DAYS_DEDUCTED';

const NO_FILES: AttachmentsSummary = { loaded: false, pending: 0, notUploaded: 0, attached: 0, checkFailed: 0 };

/** The form filled with a stored entry. */
function valuesOf(entry: RunEntry, label: string): EntryValues {
  return {
    ...EMPTY_ENTRY,
    employee_id: entry.employee_id,
    kind: entry.kind,
    code: entry.days ? '' : entry.code,
    name: entry.days ? '' : label,
    unit: entry.days ? 'DAYS' : 'AMOUNT',
    amount: entry.amount === null ? '' : (entry.amount / 100).toFixed(2),
    days: entry.days ? String(entry.days) : '',
    hours: entry.overtime_minutes === null ? '' : formatHours(entry.overtime_minutes),
    note: entry.note ?? '',
    consent_on: entry.consent_on ?? '',
  };
}

/**
 * Only what differs from the stored entry; null = nothing does. `valueOnly`: the form asks the amount and nothing else, so
 * a name or a note that somebody changed meanwhile is not put back (q967-1).
 */
function changesOf(entry: RunEntry, next: RunEntryInput, valueOnly: boolean): Omit<RunEntryUpdate, 'expected_version'> | null {
  const out: Omit<RunEntryUpdate, 'expected_version'> = {};
  if (entry.kind === 'OVERTIME') {
    if (next.overtime_minutes !== entry.overtime_minutes) out.overtime_minutes = next.overtime_minutes;
    if (next.payment_way && next.payment_way !== (entry.payment_way ?? 'IN_RUN')) out.payment_way = next.payment_way;
  } else if (next.days) {
    if (next.days !== entry.days) out.days = next.days;
    // Work days are priced by the calculation, so they are in the run.
    if (isOutside(entry)) out.payment_way = 'IN_RUN';
  } else {
    if (next.amount !== entry.amount) out.amount = next.amount;
    if (!valueOnly && !next.code) Object.assign(out, { name_ar: next.name_ar, name_en: next.name_en });
    else if (!valueOnly && next.code !== entry.code) out.code = next.code;
    if (next.payment_way && next.payment_way !== (entry.payment_way ?? 'IN_RUN')) out.payment_way = next.payment_way;
  }
  // The stored date belongs to the stored amount: with another one it is sent again.
  if (next.consent_on && (next.consent_on !== entry.consent_on || 'amount' in out || 'code' in out)) out.consent_on = next.consent_on;
  if (!valueOnly && (next.note ?? '') !== (entry.note ?? '')) out.note = next.note ?? '';
  return Object.keys(out).length > 0 ? out : null;
}

type Employees = Parameters<typeof EmployeeSelect>[0]['employees'];

/**
 * What a form may say of the net: the amount enters it, stays outside it, moves between the two, or UNKNOWN: the server has
 * not said how the item is paid, so nothing is said of the net (q1063-5).
 */
export type EntryPays = 'RUN' | 'OUTSIDE' | 'MOVES' | 'UNKNOWN';

/**
 * Add one addition / deduction / overtime to a run. Used on the run page (any employee of the run)
 * and in the employee's file (`EmployeeEntryDialog`: fixed employee, chosen month). What was typed
 * stays after any refusal. An addition or a deduction takes any name (T-0180).
 *
 * Files (T-0111 F3) need the entry's id: the entry is saved first, then the dialog stays open with the
 * files only, and closes by itself when all of them have arrived. A file never undoes the save.
 */
export function EntryDialog({
  run,
  employees,
  employeeId,
  existing,
  initialKind,
  fixedKind = false,
  title,
  description,
  submitLabel,
  monthField,
  onMissingRun,
  onRefused,
  onClose,
  onSaved,
  people,
  onSavedMany,
  editing,
  onEdited,
  onStale,
  source,
  drawer = false,
  item,
  name,
}: {
  /** The month the entry goes to; null while none is chosen (employee's file only). */
  run: PayrollRun | null;
  /** The employees to choose from; leave out with `employeeId`. */
  employees?: Employees;
  employeeId?: string;
  /** Entries already in this run, for the "same item twice" warning. */
  existing: readonly RunEntry[];
  initialKind?: EntryKind;
  /** The button that was pressed said which kind: do not ask again. */
  fixedKind?: boolean;
  title: (kind: EntryKind) => string;
  /** The line under the title; it may depend on how the item is paid: an amount outside the run never enters the net. */
  description?: ReactNode | ((pays: EntryPays) => ReactNode);
  submitLabel?: (kind: EntryKind) => string;
  /** Shown first in the form; gets the reason when the server refused this month. */
  monthField?: (refusal: EntryRefusal | null, pays: EntryPays) => ReactNode;
  onMissingRun?: () => void;
  onRefused?: (refusal: EntryRefusal) => void;
  /** `unsure`: a save got no answer, so the screen behind must read the entries again. */
  onClose: (unsure: boolean) => void;
  /** `run` as it stands after the save: it may have been calculated since the dialog opened. */
  onSaved?: (entry: RunEntry, run: PayrollRun) => void;
  /** The same entry for all of these (id → name) instead of one employee: one call, all or nothing (T-0197). */
  people?: ReadonlyMap<string, string>;
  onSavedMany?: (entries: RunEntry[]) => void;
  /** Changes this entry instead of adding one; employee and kind stay (T-0198 item 3). */
  editing?: RunEntry;
  onEdited?: (before: RunEntry, after: RunEntry) => void;
  /** Somebody else changed or deleted it: read the entries again and pass the new `editing`. */
  onStale?: () => void;
  /** Where it is typed, for the audit row (T-0244 S3); left out = the list of entries. */
  source?: EntrySource;
  /** As a drawer beside the table instead of a dialog over it. */
  drawer?: boolean;
  /**
   * The item is chosen already (T-0278 S3): only its amount and the reason are asked. `whose` stands at the top; what
   * belongs to the entry besides (another name, days instead of an amount, files) is in the list of entries.
   */
  item?: { code: string; label: string; whose: ReactNode };
  /** Whose entry it is, for the page when the form closes by itself. */
  name?: string;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const today = useTodayCivilDate();
  /** His pay of other months is read by the right in the whole company only. */
  const mayHistory = usePermissions().can(PERMISSION.payrollRunRead);
  const [values, setValues] = useState<EntryValues>(() => editing ? valuesOf(editing, lineLabel(editing)) : {
    ...EMPTY_ENTRY,
    // The form checks one employee; `submitMany` sends the whole group.
    employee_id: employeeId ?? people?.keys().next().value ?? '',
    kind: initialKind ?? EMPTY_ENTRY.kind,
    ...(item && initialKind !== 'OVERTIME' ? (isDaysCode(item.code) ? { unit: 'DAYS' as const } : { code: item.code, name: item.label }) : {}),
  });
  const [errors, setErrors] = useState<EntryErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<{ reason: EntryRefusal; runId: string } | null>(null);
  const [lost, setLost] = useState<LostSave | null>(null);
  /** The equal item found in the run after a lost answer. */
  const [found, setFound] = useState<RunEntry | null>(null);
  /** One key per new item: every retry sends it again, so the server stores the item once. */
  const [entryKey, setEntryKey] = useState(newEntryKey);
  /** Somebody else changed (or deleted) the entry that is being edited. */
  const [meanwhile, setMeanwhile] = useState<'changed' | 'gone' | null>(null);
  const valueRef = useRef<HTMLInputElement>(null);
  const [group, setGroup] = useState(() => [...(people?.keys() ?? [])]);
  /** Who of the group the server does not pay in this month. */
  const [outside, setOutside] = useState<string[]>([]);
  /** KEY_REUSED: an earlier try with other content is stored after all. */
  const [storedBefore, setStoredBefore] = useState(false);
  /** A group save got no answer. */
  const [unsure, setUnsure] = useState(false);
  const tooMany = group.length > MAX_PEOPLE_AN_ENTRY;
  const [files, setFiles] = useState(NO_FILES);
  /** The same, for the code that runs after a save was answered. */
  const filesNow = useRef(NO_FILES);
  /** The stored entry while its files are on their way; `files` = how many were chosen. */
  const [saved, setSaved] = useState<{ entry: RunEntry; run: PayrollRun; files: number } | null>(null);
  const uploading = saved !== null && files.pending > 0;
  const set = <K extends keyof EntryValues>(key: K, value: EntryValues[K]) => setValues((prev) => ({ ...prev, [key]: value }));
  // Another kind has other fields (`name` comes with T-0180); only "other" needs the note.
  useClearedErrors(values, setErrors, {
    kind: ['code', 'name', 'amount', 'days', 'hours', 'note', 'reason'],
    unit: ['code', 'name', 'amount', 'days', 'note', 'reason'],
    code: ['note'],
  });
  // "Not paid in this month" is about one month only: choosing another month clears it.
  const notInRun = refusal?.reason === 'notInRun' && refusal.runId === run?.id;

  // A picked name is in the field already, so the list offers everything again.
  const names = useEntryNames(values.kind, values.code ? '' : values.name, lineLabel, run?.pay_group_id);
  const labelOf = (item: EntryName) => (item.listed ? lineLabel(item.code) : lineLabel(item));
  /** The offered name in the field: picked, or typed in full. Otherwise the text is a new name. */
  const known = values.code ? null : sameName(names.items, values.name);
  const code = values.code || known?.code || '';
  const overtime = values.kind === 'OVERTIME';
  const inDays = !overtime && values.unit === 'DAYS';
  /** What the attendance sheet pays by itself (T-0149): an entry for the same hours would be paid on top. */
  const fromSheet = useSheetOvertime(overtime ? (run?.id ?? null) : null);
  /** The calculation takes this by itself: written here as well, it is taken twice. */
  const double = values.kind === 'DEDUCTION' ? (takenLine(names.items.find((one) => one.code === code)?.also_taken_by_system) ?? takenAlready(values.name)) : editing && code === editing.code ? takenLine(editing.also_taken_by_system) : null;
  const isNew = !overtime && !inDays && !code && names.settled && values.name.trim() !== '';
  // How an addition is paid (T-0280 S3f): the ways of the item in this pay group, and the one this entry has already.
  const asksWay = overtime || (values.kind === 'ADDITION' && !inDays);
  const itemCode = overtime ? 'OVERTIME' : code;
  const { ways, failed: waysFailed } = useEntryWays({ asks: asksWay, code: itemCode, name: values.name, isNew, names, group: run?.pay_group_id });
  const had = editing && !editing.days && asksWay ? (editing.payment_way ?? 'IN_RUN') : null;
  const kept = had && itemCode === editing?.code ? had : null;
  const wayOptions = ways ? ALL_WAYS.filter((one) => ways.ways.includes(one) || one === kept) : [];
  const way = !ways ? kept : ([values.way, had].find((one) => one && wayOptions.includes(one)) ?? ways.default);
  // Work days are always in the run; while the ways cannot be read an entry keeps its own on the server.
  const paidBy = asksWay ? (way ?? had) : 'IN_RUN';
  const pays: EntryPays = !paidBy ? 'UNKNOWN' : editing && paidBy !== (editing.payment_way ?? 'IN_RUN') ? 'MOVES' : paidBy === 'OUTSIDE_RUN' ? 'OUTSIDE' : 'RUN';
  // The English name is only useful beside a new Arabic one; a hidden field is never sent.
  const asksEnglish = !overtime && !inDays && !code && /\p{Script=Arabic}/u.test(values.name);

  function typeName(name: string) {
    setValues((prev) => ({ ...prev, name, code: '' }));
    setErrors((prev) => ({ ...prev, name: undefined }));
  }

  /**
   * An amount or work days: the field that takes its place gets the focus, before the press ends. A
   * focus in the next frame came late on a busy machine and took the keys meant for another field.
   */
  function switchUnit() {
    flushSync(() => set('unit', inDays ? 'AMOUNT' : 'DAYS'));
    valueRef.current?.focus();
  }

  /** His consent was to the stored amount; another one needs another paper. */
  function setAmount(amount: string) {
    setValues((prev) => ({ ...prev, amount, consent_on: editing?.consent_on && prev.consent_on === editing.consent_on && amount !== prev.amount ? '' : prev.consent_on }));
  }

  async function submitEdit(before: RunEntry, next: RunEntryInput, target: PayrollRun): Promise<boolean> {
    const change = changesOf(before, next, !!item);
    if (!change) {
      onClose(false);
      return false;
    }
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    setMeanwhile(null);
    // The same change sent again after a lost answer changes nothing more.
    const body: RunEntryUpdate = { ...change, expected_version: before.version ?? 0, reason: values.reason.trim() };
    const outcome = await callApi(() => payrollApi.updateEntry(client, target.id, before.id, body, source));
    if (outcome.ok) {
      onEdited?.(before, { ...outcome.data, file_count: outcome.data.file_count ?? before.file_count, unusable_file_count: outcome.data.unusable_file_count ?? before.unusable_file_count });
      return false;
    }
    setSaving(false);
    const { details, code: failed } = outcome.failure;
    const gone = failed === 'NOT_FOUND';
    const stale = gone || details.some((detail) => detail.code === 'STALE_VERSION');
    // The drawer behind may be gone by now, and this form with it.
    unread.late(notSaved({ reason: entryRefusalOf(details), meanwhile: stale ? (gone ? 'gone' : 'changed') : null, failure: outcome.failure }));
    if (stale) {
      setMeanwhile(gone ? 'gone' : 'changed');
      onStale?.();
      return false;
    }
    const refused = entryRefusalOf(details);
    if (refused) {
      setRefusal({ reason: refused, runId: target.id });
      onRefused?.(refused);
      return false;
    }
    const shown = entryServerErrors(details);
    if (Object.keys(shown).length > 0) {
      setErrors(shown);
      if (shown.way) names.again();
      if (shown.name && !item) set('code', '');
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  /** After a lost answer: is the item in the run now? null = the entries could not be read. */
  async function lookFor(save: LostSave): Promise<{ entry: RunEntry | null } | null> {
    const entries = await callApi(() => payrollApi.listEntries(client, save.run.id));
    if (!entries.ok) return null;
    const others = entries.data.items.filter((entry) => !save.before.has(entry.id));
    return { entry: findSameEntry(others, save.body, lineLabel) };
  }

  async function leave(entry: RunEntry, target: PayrollRun) {
    setSaving(true);
    // Someone may have calculated the run while the dialog was open: the message follows its state now.
    const fresh = await callApi(() => payrollApi.getRun(client, target.id));
    const { loaded, attached, checkFailed } = filesNow.current;
    onSaved?.(loaded ? { ...entry, file_count: attached - checkFailed, unusable_file_count: checkFailed } : entry, fresh.ok ? fresh.data : target);
  }

  async function finish(entry: RunEntry, target: PayrollRun) {
    if (filesNow.current.pending === 0) return leave(entry, target);
    setSaved({ entry, run: target, files: filesNow.current.pending });
    setSaving(false);
  }

  // Every chosen file arrived. One that was refused, cancelled or not sent keeps the dialog open.
  const allArrived = saved !== null && files.loaded && files.pending === 0 && files.notUploaded === 0 && files.attached >= saved.files;
  const leaveNow = useRef(leave);
  useEffect(() => {
    leaveNow.current = leave;
  });
  useEffect(() => {
    if (allArrived && saved) void leaveNow.current(saved.entry, saved.run);
  }, [allArrived, saved]);

  /**
   * One call for the whole group. The key stays the same for every try of this form, so a save whose
   * answer was lost is never stored twice, and no search for it is needed.
   */
  async function submitMany(item: RunEntryInput, target: PayrollRun): Promise<boolean> {
    if (tooMany) return false;
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    setOutside([]);
    const same: Omit<RunEntryInput, 'employee_id'> & { employee_id?: string } = { ...item };
    delete same.employee_id;
    const body = { ...same, employee_ids: group, idempotency_key: entryKey };
    const outcome = await callApi(() => payrollApi.addEntries(client, target.id, body));
    if (outcome.ok) {
      onSavedMany?.(outcome.data.items);
      return false;
    }
    setSaving(false);
    const { details } = outcome.failure;
    const refusedPeople = peopleAt(details, group);
    const refused = entryRefusalOf(details);
    const shown = entryServerErrors(details.filter((detail) => !detail.field.startsWith('employee_ids')));
    if (details.some((detail) => detail.code === 'KEY_REUSED')) {
      setStoredBefore(true);
      setUnsure(true);
    } else if (refusedPeople.length > 0) setOutside(refusedPeople);
    else if (refused) {
      setRefusal({ reason: refused, runId: target.id });
      onRefused?.(refused);
    } else if (Object.keys(shown).length > 0) {
      setErrors(shown);
      if (shown.way) names.again();
      if (shown.name) set('code', '');
      return true;
    } else {
      if (['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(outcome.failure.code)) setUnsure(true);
      setFailure(outcome.failure);
    }
    return false;
  }

  /** The server wants a note that says what this item is; a form without a note field takes the reason, and says so. */
  const reasonIsNote = !!item && !editing && !overtime && (inDays || isOtherEntryCode(code));

  /** The form as it would be sent. */
  function check() {
    const reason = values.reason.trim();
    // Of a named item only the reason is asked; where the entry must also say what it is, the reason says it.
    const says = item && !values.note.trim() ? { note: reasonIsNote ? reason : '' } : {};
    // What is shown is sent, also a single way: the server refuses it when the setting changed meanwhile.
    return validateEntry({ ...values, ...says, code, name_en: asksEnglish ? values.name_en : '', way: asksWay ? way : null });
  }
  // The server keeps no reason of a change that changes nothing: then there is nothing to save (q966-6).
  const wouldBe = editing ? check().body : undefined;
  const unchanged = !!editing && !!wouldBe && !changesOf(editing, wouldBe, !!item);

  async function submit() {
    if (saved) {
      await leave(saved.entry, saved.run);
      return false;
    }
    const reason = values.reason.trim();
    const checked = check();
    if (unchanged) return false;
    const unclear = reasonError(reason, editing ? 'edit' : 'add');
    const wrong: EntryErrors = { ...checked.errors, ...(unclear ? { reason: unclear } : {}) };
    if (item) delete wrong.note;
    setErrors(wrong);
    if (!checked.body || unclear) return true;
    checked.body.reason = reason;
    if (!run) {
      onMissingRun?.();
      return false;
    }
    if (people) return submitMany(checked.body, run);
    if (editing) return submitEdit(editing, checked.body, run);
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    // The answer to the last save was lost: look before saving again, so nothing is stored twice.
    if (lost && !found) {
      const seen = await lookFor(lost);
      if (!seen || seen.entry) {
        setSaving(false);
        if (seen) setFound(seen.entry);
        else setFailure(NETWORK_FAILURE);
        return false;
      }
    }
    const before = new Set([...existing.map((entry) => entry.id), ...(lost?.before ?? []), ...(found ? [found.id] : [])]);
    // "Save another one like it" is a new item on purpose.
    const key = found ? newEntryKey() : entryKey;
    setEntryKey(key);
    const body: RunEntryInput = { ...checked.body, idempotency_key: key };
    const outcome = await callApi(() => payrollApi.addEntry(client, run.id, body, source));
    if (outcome.ok) {
      await finish(outcome.data, run);
      return false;
    }
    setFound(null);
    // KEY_REUSED: an earlier save with other content arrived after all; show that item.
    const reused = outcome.failure.details.some((detail) => detail.code === 'KEY_REUSED');
    if (reused || ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(outcome.failure.code)) {
      const save: LostSave = reused && lost ? lost : { run, body, before };
      setLost(save);
      const seen = await lookFor(save);
      setSaving(false);
      if (seen?.entry) setFound(seen.entry);
      else setFailure(outcome.failure);
      return false;
    }
    setLost(null);
    setSaving(false);
    const refused = entryRefusalOf(outcome.failure.details);
    if (refused) {
      setRefusal({ reason: refused, runId: run.id });
      onRefused?.(refused);
      return refused === 'notInRun';
    }
    const shown = entryServerErrors(outcome.failure.details);
    if (Object.keys(shown).length > 0) {
      setErrors(shown);
      if (shown.way) names.again();
      // The picked name is gone: what stands in the field is then a typed name.
      if (shown.name && !item) set('code', '');
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const other = !overtime && !inDays && isOtherEntryCode(code);
  const shownName = known ? labelOf(known) : values.name.trim();
  const amount = inDays ? null : parseSar(values.amount);
  const typed = toLatinDigits(values.amount.trim());
  const understood = amount === null || typed === formatSar(amount) || typed === sarInputValue(amount) ? null : formatSar(amount);
  const days = inDays ? parseDays(values.days) : null;
  const minutes = parseOvertime(values.hours);
  const month = run ? monthLabel(run.month) : '';
  let preview: string | null = null;
  if (run && overtime && minutes !== null) {
    const sentence = waysFailed ? (had ? 'pre.overtimeKept' : 'pre.overtimeUnknown') : way === 'OUTSIDE_RUN' ? 'pre.overtimeOutside' : way ? 'pre.overtime' : null;
    if (sentence) preview = t(sentence, { hours: formatHours(minutes), month, ...(had ? { way: t(`paySettings.items.pay.way.${had}`) } : {}) });
  }
  else if (run && days !== null) preview = t(`pre.days.${values.kind}`, { days: t('payslip.days', { count: days }), month });
  else if (run && !overtime && shownName && amount !== null) {
    // Until the server says how the item is paid nothing is promised of the salary.
    const sentence = values.kind === 'DEDUCTION' ? 'pre.deduction' : waysFailed ? (had ? 'pre.additionKept' : 'pre.additionUnknown') : way === 'OUTSIDE_RUN' ? 'pre.outside' : way ? 'pre.addition' : null;
    if (sentence) preview = t(sentence, { amount: formatSar(amount), month, type: asTyped(shownName), ...(had ? { way: t(`paySettings.items.pay.way.${had}`) } : {}) });
  }
  const sameFor = (employee_id: string) =>
    findSameEntry(
      existing,
      {
        employee_id,
        kind: values.kind,
        code: overtime || inDays ? null : code || null,
        name_ar: overtime || inDays || code ? null : shownName,
        amount: overtime ? null : amount,
        overtime_minutes: overtime ? minutes : null,
        days,
      },
      lineLabel,
    ) !== null;
  const twice = !preview ? [] : people ? group.filter(sameFor) : sameFor(values.employee_id) ? [values.employee_id] : [];
  const alsoOnSheet = !fromSheet ? [] : (people ? group : [values.employee_id]).filter((id) => (fromSheet.get(id) ?? 0) > 0);
  const namesOf = (ids: readonly string[]) => ids.map((id) => people?.get(id) ?? '').join(t('common.comma'));

  /** For the page, if this form closes by itself (q974-13). */
  const notSaved = (now: { reason: EntryRefusal | null; meanwhile: 'changed' | 'gone' | null; failure: ApiFailure | null }) =>
    entryNotSaved(t, {
      ...now,
      what: editing ? 'edit' : 'add',
      name: name ?? (people ? namesOf(group) : ''),
      item: editing ? lineLabel(editing) : overtime ? t('kind.OVERTIME') : (item?.label ?? shownName),
      month,
    });
  const unread = useUnread(!saving && (refusal || meanwhile || failure) ? notSaved({ reason: refusal?.reason ?? null, meanwhile, failure }) : null);

  const Form = drawer ? DrawerForm : FormDialog;
  const amountError = errors.amount ? t(item && !values.amount.trim() ? 'drawer.amountError' : errors.amount) : undefined;
  return (
    <Form
      title={title(values.kind)}
      description={saved ? undefined : typeof description === 'function' ? description(pays) : description}
      saving={saving || uploading}
      savingLabel={uploading ? t('files.uploading') : undefined}
      failure={failure}
      denied={t('amountsRight.denied')}
      hasErrors={Object.values(errors).some(Boolean)}
      // The entry is stored: closing is not a cancel any more.
      onClose={() => {
        unread.read();
        if (saved) void leave(saved.entry, saved.run);
        else onClose(lost !== null || unsure);
      }}
      hideCancel={saved !== null}
      onSubmit={submit}
      submitDisabled={unchanged}
      submitLabel={saved ? t('files.done') : found ? t('lost.saveAnother') : submitLabel?.(values.kind)}
      stickyActions
    >
      {item?.whose}
      {saved ? null : (
        <>
          {item && errors.name ? (
            <InlineMessage tone="danger" role="alert">
              {t(errors.name)}
            </InlineMessage>
          ) : null}
          {lost && found ? (
            <InlineMessage tone="warning" role="alert">
              <p>
                {t('lost.found', {
                  month: monthLabel(lost.run.month),
                  item:
                    found.kind === 'OVERTIME'
                      ? `${t('kind.OVERTIME')} ${formatHours(found.overtime_minutes ?? 0)}`
                      : `${lineLabel(found)} ${found.days ? entryText(found, t) : formatSar(found.amount ?? 0)}`,
                })}
              </p>
              <Button type="button" size="sm" className="mt-2 max-sm:h-11 max-sm:w-full" disabled={saving} onClick={() => void finish(found, lost.run)}>
                {t('lost.keep')}
              </Button>
            </InlineMessage>
          ) : lost && failure ? (
            <InlineMessage tone="warning" role="status">
              {t('lost.unsure')}
            </InlineMessage>
          ) : null}
          {people ? (
            <GroupMessages
              outside={namesOf(outside)}
              rest={outside.length > 0 ? group.length - outside.length : 0}
              onDropOutside={() => {
                setGroup((prev) => prev.filter((id) => !outside.includes(id)));
                setOutside([]);
              }}
              tooMany={tooMany}
              storedBefore={storedBefore}
              retry={unsure && !!failure}
              month={month}
            />
          ) : null}
          {editing && meanwhile ? (
            <InlineMessage tone="warning" role="alert">
              {meanwhile === 'gone' ? t('edit.gone') : <RiyalText>{t('edit.changed', { item: [asTyped(lineLabel(editing)), entryText(editing, t), isOutside(editing) && t('entries.way.outside'), editing.note && asTyped(editing.note)].filter(Boolean).join(t('common.comma')) })}</RiyalText>}
            </InlineMessage>
          ) : null}
          {refusal?.reason === 'closed' ? (
            <InlineMessage tone="danger" role="alert">
              {t(editing ? 'edit.closed' : monthField ? 'err.closed' : 'err.closedRun')}
            </InlineMessage>
          ) : refusal?.reason === 'trial' ? (
            <InlineMessage tone="danger" role="alert">
              {t('trial.noEntries')}
            </InlineMessage>
          ) : null}
          {monthField?.(notInRun ? 'notInRun' : null, pays)}
          {notInRun && !monthField && !employees ? (
            <InlineMessage tone="danger" role="alert">
              {t('err.notInRun', { month })}
            </InlineMessage>
          ) : null}
          {employees ? (
            <Field
              label={t('col.employee')}
              required
              error={errors.employee_id ? t(errors.employee_id) : notInRun ? t('err.notInRun', { month }) : undefined}
            >
              {(control) => (
                <EmployeeSelect
                  control={control}
                  employees={employees}
                  value={values.employee_id}
                  onChange={(id) => {
                    set('employee_id', id);
                    setRefusal(null);
                  }}
                  placeholder={t('entries.pickEmployee')}
                />
              )}
            </Field>
          ) : null}
          {fixedKind ? null : (
            <Field label={t('entries.kindLabel')} required>
              {(control) => (
                <Select
                  {...control}
                  value={values.kind}
                  // Another kind has other names: a picked one is cleared, a typed one stays.
                  onChange={(event) => {
                    const kind = event.target.value as EntryKind;
                    setValues((prev) => ({ ...prev, kind, code: '', name: prev.code ? '' : prev.name }));
                  }}
                >
                  {ENTRY_KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {t(`kind.${kind}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          )}
          {!item && !overtime && !inDays ? (
            <>
              <Field
                label={t('entries.typeLabel')}
                hint={t(`entries.nameHint.${values.kind}`)}
                required
                error={errors.name ? t(errors.name) : undefined}
              >
                {(control) => (
                  <EntryNameField
                    control={control}
                    value={values.name}
                    items={names.items}
                    labelOf={labelOf}
                    onType={typeName}
                    onPick={(item) => {
                      typeName(labelOf(item));
                      set('code', item.code);
                    }}
                  />
                )}
              </Field>
              <div role="status" aria-live="polite" className="flex flex-col gap-2 empty:hidden">
                {names.otherKind && !code ? (
                  <InlineMessage tone="warning">
                    {t(`entries.otherKind.${names.otherKind.kind}`, { name: labelOf(names.otherKind) })}
                  </InlineMessage>
                ) : isNew && !errors.name ? (
                  <p className="text-xs text-muted-foreground">{t('entries.newName')}</p>
                ) : null}
                {double && !errors.name ? <InlineMessage tone="warning">{t(`names.twice.${double}`)}</InlineMessage> : null}
              </div>
            </>
          ) : null}
          {item && double ? <InlineMessage tone="warning">{t(`names.twice.${double}`)}</InlineMessage> : null}
          {code === 'PRIOR_UNDERPAYMENT' && !people && values.employee_id && mayHistory ? <UnpaidSalaryHint employeeId={values.employee_id} /> : null}
          {overtime ? (
            <Field label={t('entries.hoursLabel')} hint={t('entries.hoursHint')} required error={errors.hours ? t(errors.hours) : undefined}>
              {(control) => <Input {...control} inputMode="numeric" dir="ltr" value={values.hours} onChange={(event) => set('hours', event.target.value)} />}
            </Field>
          ) : inDays ? (
            <Field label={t('entries.daysLabel')} hint={t('entries.daysHint')} required error={errors.days ? t(errors.days) : undefined}>
              {(control) => <Input {...control} ref={valueRef} inputMode="numeric" dir="ltr" value={values.days} onChange={(event) => set('days', event.target.value)} />}
            </Field>
          ) : (
            <Field label={t(item ? 'drawer.amount' : 'entries.amountLabel')} hint={item ? undefined : t('entries.amountHint')} required error={amountError}>
              {(control) => <Input {...control} ref={valueRef} inputMode="decimal" dir="ltr" placeholder={item ? '0.00' : undefined} value={values.amount} onChange={(event) => setAmount(event.target.value)} />}
            </Field>
          )}
          {/* What was understood, before it is saved. Always mounted, so a screen reader announces it. */}
          {!overtime && !inDays ? (
            <p role="status" className="-mt-2 text-sm text-muted-foreground empty:hidden">
              {understood === null ? null : <RiyalText>{t('drawer.understood', { amount: understood })}</RiyalText>}
            </p>
          ) : null}
          {asksWay ? <EntryWayField options={wayOptions} standard={ways?.default ?? null} value={way} overtime={overtime} error={errors.way ? t(errors.way) : undefined} onChange={(next) => set('way', next)} /> : null}
          {/*
            Beside the hours, before saving (walk 10, fault 5): at the end of the dialog it stood below the files and
            the preview, out of sight. Always mounted, so a screen reader announces it when the answer comes.
          */}
          {overtime ? (
            <div role="status" aria-live="polite" className="-mt-2 flex flex-col gap-2 empty:hidden">
              {fromSheet && !saved ? (
                alsoOnSheet.length === 0 ? (
                  <p className="text-sm text-muted-foreground">{t('runAttendance.hint')}</p>
                ) : (
                  <InlineMessage tone="warning">
                    {people
                      ? t('runAttendance.warnMany', { names: namesOf(alsoOnSheet) })
                      : t('runAttendance.warnOne', { h: t('payslip.hours', { h: formatHours(fromSheet.get(values.employee_id) ?? 0) }) })}
                  </InlineMessage>
                )
              ) : null}
            </div>
          ) : item ? null : (
            <Button type="button" variant="ghost" size="sm" className="-mt-2 self-start text-primary max-sm:h-11" onClick={switchUnit}>
              {t(inDays ? 'entries.useAmount' : 'entries.useDays')}
            </Button>
          )}
          {code === PRIOR_OVERPAYMENT && !overtime && !inDays ? (
            people ? (
              <InlineMessage tone="info">{t('consent.many')}</InlineMessage>
            ) : (
              <Field label={t('consent.date')} hint={t('consent.entryHint')} error={errors.consent_on ? t(errors.consent_on) : undefined}>
                {(control) => <Input {...control} type="date" max={today} value={values.consent_on} onChange={(event) => set('consent_on', event.target.value)} />}
              </Field>
            )
          ) : null}
          <Field label={t(editing ? 'reason.editLabel' : 'reason.label')} hint={t(reasonIsNote ? 'reason.hintNote' : 'reason.hint')} required error={errors.reason ? t(errors.reason) : undefined}>
            {(control) => <Input {...control} value={values.reason} maxLength={reasonIsNote ? 200 : 300} onChange={(event) => set('reason', event.target.value)} />}
          </Field>
          {unchanged && values.reason.trim() ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t('edit.nothing')}
            </p>
          ) : null}
          {item ? null : <Field
            label={t('col.note')}
            hint={t(inDays ? 'entries.noteDaysHint' : other ? 'entries.noteOtherHint' : 'entries.noteHint')}
            required={other || inDays}
            error={errors.note ? t(errors.note) : undefined}
          >
            {(control) => <Input {...control} value={values.note} onChange={(event) => set('note', event.target.value)} />}
          </Field>}
          {/* It appears while the name is typed: after the other fields, so that Tab goes from the name to the amount. */}
          {asksEnglish ? (
            <Field label={t('entries.nameEnLabel')} hint={t('entries.nameEnHint')} error={errors.name_en ? t(errors.name_en) : undefined}>
              {(control) => (
                <Input {...control} dir="ltr" lang="en" value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />
              )}
            </Field>
          ) : null}
          {item || overtime || inDays ? null : <EntryNamesLink />}
          {people ? (
            <details className="text-sm">
              <summary className="cursor-pointer rounded-input py-2 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">
                {t('many.who', { n: group.length })}
              </summary>
              <p className="text-muted-foreground">{namesOf(group)}</p>
            </details>
          ) : null}
        </>
      )}
      {/* A file belongs to one entry: a group adds its files later; a stored entry has its own files button. */}
      {people || editing || item ? null : (
        <EntryFilesField
          entryId={saved?.entry.id ?? null}
          onSummaryChange={(summary) => {
            filesNow.current = summary;
            setFiles(summary);
          }}
        />
      )}
      {/* Always mounted, so a screen reader announces the sentence when it appears or changes. */}
      <div role="status" aria-live="polite" className="flex flex-col gap-2">
        {saved ? (
          <InlineMessage tone={uploading || allArrived ? 'success' : 'warning'}>
            {t(uploading || allArrived ? 'files.savedUploading' : 'files.savedNotUploaded')}
          </InlineMessage>
        ) : preview && !item ? (
          <InlineMessage tone="info">
            <p className="font-semibold">{t('add.before')}</p>
            <p>
              <RiyalText>{preview}</RiyalText>
            </p>
            {people ? (
              <p className="font-semibold">
                {t('many.each', { count: group.length })}{' '}
                {amount !== null && !overtime ? <RiyalText>{t('many.total', { amount: formatSar(amount * group.length) })}</RiyalText> : null}
              </p>
            ) : null}
          </InlineMessage>
        ) : preview && waysFailed ? (
          // A drawer repeats nothing it shows already, but that the way is not known is said there as well (q1063-1).
          <InlineMessage tone="info">
            <RiyalText>{preview}</RiyalText>
          </InlineMessage>
        ) : null}
        {twice.length > 0 && !saved ? (
          <InlineMessage tone="warning">{people ? t('many.dup', { names: namesOf(twice) }) : t('pre.dup')}</InlineMessage>
        ) : null}
      </div>
    </Form>
  );
}

const NO_ANSWER: readonly string[] = ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'];

/** What the page says of an entry when its form has closed by itself: what was not saved, for whom, why, and what to do. */
function entryNotSaved(
  t: ReturnType<typeof usePayrollTranslation>['t'],
  { what, name, item, month, reason, meanwhile, failure }: { what: 'add' | 'edit' | 'delete'; name: string; item: string; month: string; reason: EntryRefusal | null; meanwhile: 'changed' | 'gone' | null; failure: ApiFailure | null },
): Unread {
  const doubt = !reason && !meanwhile && !!failure && NO_ANSWER.includes(failure.code);
  const why = reason
    ? t(reason === 'trial' ? 'trial.noEntries' : reason === 'notInRun' ? 'err.notInRun' : what === 'add' ? 'err.closedRun' : what === 'edit' ? 'edit.closed' : 'err.deleteClosed', { month })
    : meanwhile
      ? t(`unread.entry.${meanwhile}`)
      : t(doubt ? 'unread.entry.unknown' : failure?.kind === 'denied' ? 'amountsRight.denied' : 'unread.entry.failed');
  return {
    title: t(doubt ? 'unread.entry.doubt' : `unread.entry.${what}`, { item, name: name || t('common.unknownEmployee') }),
    body: (
      <>
        <p>{why}</p>
        <p>{t('unread.entry.next')}</p>
      </>
    ),
  };
}

/** What stops an entry for a group. Nothing was stored for anybody then, except with `storedBefore`. */
function GroupMessages({
  outside,
  rest,
  onDropOutside,
  tooMany,
  storedBefore,
  retry,
  month,
}: {
  /** The names the server refused; '' = nobody. */
  outside: string;
  /** How many of the group are left without them. */
  rest: number;
  onDropOutside: () => void;
  tooMany: boolean;
  storedBefore: boolean;
  retry: boolean;
  month: string;
}) {
  const { t } = usePayrollTranslation();
  return (
    <>
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('many.tooMany', { max: MAX_PEOPLE_AN_ENTRY })}
        </InlineMessage>
      ) : null}
      {outside ? (
        <InlineMessage tone="danger" role="alert">
          <p>{t('many.outside', { month, names: outside })}</p>
          {rest > 0 ? (
            <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={onDropOutside}>
              {t('many.drop', { count: rest })}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {storedBefore ? (
        <InlineMessage tone="warning" role="alert">
          {t('many.stored')}
        </InlineMessage>
      ) : retry ? (
        <InlineMessage tone="warning" role="status">
          {t('many.retry')}
        </InlineMessage>
      ) : null}
    </>
  );
}

/** Confirms, then deletes one entry of an open run (the run page and the employee's file). */
export function DeleteEntryDialog({
  entry,
  month,
  onClose,
  onDeleted,
  onRefused,
  source,
  name = '',
}: {
  entry: RunEntry;
  /** `YYYY-MM` of the run. */
  month: string;
  onClose: () => void;
  onDeleted: () => void;
  /** The run closed meanwhile: the screen behind reads it again. */
  onRefused?: () => void;
  /** As {@link EntryDialog}. */
  source?: EntrySource;
  name?: string;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const [saving, setSaving] = useState(false);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const closed = !!failure && entryRefusalOf(failure.details) === 'closed';
  const trial = !!failure && entryRefusalOf(failure.details) === 'trial';
  // Somebody changed it after it was shown (q552-2): nothing is deleted, and the screen reads it again.
  const isStale = ({ details }: ApiFailure) => details.some(({ code }) => code === 'STALE_VERSION');
  const changed = !!failure && isStale(failure);
  const notDeleted = (why: ApiFailure) =>
    entryNotSaved(t, { what: 'delete', name, item: lineLabel(entry), month: monthLabel(month), reason: entryRefusalOf(why.details), meanwhile: isStale(why) ? 'changed' : null, failure: why });
  const unread = useUnread(failure && !saving ? notDeleted(failure) : null);

  async function submit() {
    const unclear = reasonError(reason, 'delete');
    setError(unclear);
    if (unclear) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callDelete(() => payrollApi.deleteEntry(client, entry.run_id, entry.id, entry.version ?? 0, reason.trim(), source));
    setSaving(false);
    // Already gone (another tab) = the wanted result.
    if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
      onDeleted();
      return false;
    }
    setFailure(outcome.failure);
    unread.late(notDeleted(outcome.failure));
    if (isStale(outcome.failure) || entryRefusalOf(outcome.failure.details) === 'closed') onRefused?.();
    return false;
  }

  return (
    <FormDialog
      title={t(isOutside(entry) ? 'del.titleOutside' : 'del.title', { type: lineLabel(entry), month: monthLabel(month) })}
      description={[t(isOutside(entry) ? 'del.textOutside' : 'del.text'), hasFiles(entry) && t('del.files')].filter(Boolean).join(' ')}
      saving={saving}
      failure={closed || changed || trial ? null : failure}
      denied={t('amountsRight.denied')}
      hasErrors={false}
      onClose={() => {
        unread.read();
        onClose();
      }}
      onSubmit={submit}
      submitLabel={t('entries.remove')}
      submitVariant="destructive"
      hideSubmit={changed}
    >
      {closed ? (
        <InlineMessage tone="danger" role="alert">
          {t('err.deleteClosed')}
        </InlineMessage>
      ) : null}
      {changed ? (
        <InlineMessage tone="warning" role="alert">
          {t('err.deleteChanged')}
        </InlineMessage>
      ) : null}
      {trial ? (
        <InlineMessage tone="danger" role="alert">
          {t('trial.noEntries')}
        </InlineMessage>
      ) : null}
      {changed ? null : (
        <Field label={t('reason.deleteLabel')} hint={t('reason.hint')} required error={error ? t(error) : undefined}>
          {(control) => (
            <Input
              {...control}
              value={reason}
              maxLength={300}
              onChange={(event) => {
                setReason(event.target.value);
                setError(null);
              }}
            />
          )}
        </Field>
      )}
    </FormDialog>
  );
}
