import type { Schemas } from '@datropix/api-client';
import { type ApiFailure, type CallOutcome, isUnsure } from '@/lib/apiResult';
import { type FormulaPart, sameParts } from '@/modules/payroll/formula/formulaModel';

// What a company states about settlements (T-0290 S-C) and the formulas of its pay groups (S-B). The rules are the server's
// (`eos/src/settlement_settings.rs`, `settlement_formulas.rs`).

export type SettlementSettings = Schemas['SettlementSettings'];
export type SettlementSettingsInput = Schemas['SettlementSettingsInput'];
export type SettlementSettingName = Schemas['SettlementSettingName'];
export type GroupLeavePay = Schemas['GroupLeavePay'];
export type GroupLeavePayInput = Schemas['GroupLeavePayInput'];
export type SettlementFormulas = Schemas['SettlementFormulas'];
export type SettlementFormulaBase = Schemas['SettlementFormulaBase'];
export type SettlementFormulaInput = Schemas['SettlementFormulaInput'];
export type SettlementFormulaPreviewInput = Schemas['SettlementFormulaPreviewInput'];
export type SettlementFormulaPreview = Schemas['SettlementFormulaPreview'];
export type FormulaKind = Schemas['SettlementFormulaKind'];
export type FormulaSample = Schemas['SettlementFormulaSample'];
export type FormulaVersion = Schemas['SettlementFormulaVersion'];
export type GroupFormulas = Schemas['GroupSettlementFormulas'];

export const MIN_DAYS = Array.from({ length: 31 }, (_, index) => index + 1);

/** The pay group of the address, or the first one when it names none. One that is not there is never replaced by another: what is changed would be changed for that one (q1152-2). */
export const groupOf = <T extends { pay_group_id: string }>(groups: readonly T[], asked: string | null): T | undefined => (asked ? groups.find(({ pay_group_id }) => pay_group_id === asked) : groups[0]);

// ---- Versions of a formula ----

export const versionsOf = (group: GroupFormulas, kind: FormulaKind): FormulaVersion[] => group.versions.filter(({ formula }) => formula === kind);
export const lastOf = (versions: readonly FormulaVersion[]) => versions.find(({ last }) => last) ?? null;
/** The version that counts for a last working day on `day`; null: none yet, the rules of the company pay. */
export const versionOn = (versions: readonly FormulaVersion[], day: string): FormulaVersion | null =>
  versions.filter(({ effective_from, replaced }) => !replaced && effective_from <= day).sort((a, b) => a.effective_from.localeCompare(b.effective_from)).at(-1) ?? null;
/** One that starts on `from` counts until the next version: its first day; null: until another is saved. */
export const nextAfter = (versions: readonly FormulaVersion[], from: string): string | null =>
  versions.filter(({ effective_from, replaced }) => !replaced && effective_from > from).map(({ effective_from }) => effective_from).sort()[0] ?? null;

/** The allowances a formula names, each once. */
export const allowancesOf = (parts: readonly FormulaPart[]): string[] => [...new Set(parts.flatMap((part) => (part.type === 'ITEM' ? [part.code] : [])))];

/** Those that saved versions name and that are not in use any more. */
export const offCodes = ({ formulas, groups }: Pick<SettlementFormulas, 'formulas' | 'groups'>): string[] => {
  const inUse = new Set(formulas.flatMap(({ words }) => words.items.map(({ code }) => code)));
  const named = groups.flatMap(({ versions }) => versions.flatMap(({ stated }) => allowancesOf(stated?.parts ?? [])));
  return [...new Set(named)].filter((code) => !inUse.has(code));
};

const same = (a: readonly FormulaPart[] | null, b: readonly FormulaPart[] | null) => (a === null || b === null ? a === b : sameParts(a, b));
/** What was sent is the version that was saved last, and it was not there before. */
export function formulaStands(now: SettlementFormulas, groupId: string, sent: SettlementFormulaInput): boolean {
  const group = now.groups.find(({ pay_group_id }) => pay_group_id === groupId);
  const last = group ? lastOf(versionsOf(group, sent.formula)) : null;
  return !!last && last.id !== sent.expected_last_id && last.effective_from === sent.effective_from && same(last.stated?.parts ?? null, sent.parts);
}

const listOf = (codes: readonly string[]) => [...codes].sort().join();
export const sameCodes = (a: readonly string[], b: readonly string[]) => listOf(a) === listOf(b);
export const leavePayStands = (now: SettlementSettings, groupId: string, sent: GroupLeavePayInput): boolean => {
  const group = now.groups.find(({ pay_group_id }) => pay_group_id === groupId);
  return group?.basis === sent.basis && sameCodes(group.allowances.map(({ code }) => code), sent.allowance_codes);
};

// ---- Saving ----

export type Saved<T> =
  | { kind: 'saved'; now: T }
  /** Somebody else saved meanwhile: nothing was stored, and this is how it stands. */
  | { kind: 'stale'; now: T | null }
  /** No answer came. `now` does not have it, or could not be read: then it is not known. */
  | { kind: 'unknown'; now: T | null }
  | { kind: 'refused'; failure: ApiFailure };

/**
 * Saves once. Every request names the version it saw, so the same one twice is never stored twice: where no answer came, what stands is
 * read, and a second try that is refused as stale can be the first one that arrived (`again`).
 */
export async function saveAndLook<T>(send: () => Promise<CallOutcome<T>>, read: () => Promise<CallOutcome<T>>, stands: (now: T) => boolean, again = false): Promise<Saved<T>> {
  const sent = await send();
  if (sent.ok) return { kind: 'saved', now: sent.data };
  const stale = sent.failure.details.some(({ code }) => code === 'STALE_VERSION');
  if (!stale && !isUnsure(sent.failure)) return { kind: 'refused', failure: sent.failure };
  const now = await read();
  if (now.ok && (!stale || again) && stands(now.data)) return { kind: 'saved', now: now.data };
  return { kind: stale ? 'stale' : 'unknown', now: now.ok ? now.data : null };
}
