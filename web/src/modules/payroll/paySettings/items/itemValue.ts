import type { ApiClient } from '@datropix/api-client';
import { useEffect, useMemo, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type FormulaPart, type FormulaProblem, type FormulaProblemCode, type FormulaWords, type Vocabulary, isBeyondField, problemsOf, sameParts } from '../../formula/formulaModel';
import { payrollApi } from '../../payrollApi';
import type { PayItem, PayItemKind, PayItemSetting, PayItemSettingInput } from '../../payrollTypes';
import { type AdditionWays, START_WAYS, sameWays, waysInForce, waysInput } from './additionWays';

// How an allowance is worked out and how an addition is paid, for the company and for each pay group (T-0280 S3, server:
// `payroll::item_settings`).

/** `AS_COMPANY`: a pay group states nothing and follows the company. Empty: nothing is chosen yet. */
export type Way = '' | 'AS_COMPANY' | PayItemSetting['calculation'];
export interface Choice {
  way: Way;
  /** Kept while another way is chosen, so that changing one's mind loses nothing. */
  parts: readonly FormulaPart[];
  /** How an addition is paid. Null: as the company, and for everything that is always in the run. */
  paid: AdditionWays | null;
}
const NO_CHOICE: Choice = { way: '', parts: [], paid: null };
/** An addition is always an amount somebody enters: only how it is paid can be chosen. */
const NEW_ADDITION: Choice = { way: 'FIXED_AMOUNT', parts: [], paid: START_WAYS };

/** The one item of the contract that can have a formula. Its amount, its names and that it is paid at all stay with the contract. */
export const isHousing = ({ source, code }: Pick<PayItem, 'source' | 'code'>) => source === 'CONTRACT' && code === 'HOUSING';

/** What can be written about the contract: a description of housing and of the other allowances. Both have the version of their setting. */
export const isDescribed = ({ source, code }: Pick<PayItem, 'source' | 'code'>) => source === 'CONTRACT' && (code === 'HOUSING' || code === 'OTHER');

/** The scope of the whole company; any other is the id of a pay group. */
export const WHOLE_COMPANY = '';

interface Scope {
  status: 'loading' | 'failed' | 'ready';
  failure?: ApiFailure;
  /** As the server has it; null for an item that is not saved yet. */
  setting: PayItemSetting | null;
  choice: Choice;
}

/** What the server said about exactly these parts. */
interface Answer {
  key: string;
  problems: FormulaProblem[];
  failed?: boolean;
}

export type ValueOutcome =
  | { kind: 'saved'; item: PayItem }
  /** The problem stands at the field. */
  | { kind: 'atField' }
  | { kind: 'stale' | 'notSaved' | 'unknown' }
  /** 404: the item, or the pay group, is not there any more. */
  | { kind: 'missing'; failure: ApiFailure }
  | { kind: 'refused'; failure: ApiFailure };
/** `changed`: a part was saved, also when the whole was not. */
export type SavedValue = ValueOutcome & {
  changed: boolean;
  /** The item with what was saved so far. */
  after: PayItem;
  /** Somebody else changed housing meanwhile, and not how it is worked out: its description in `after` may be an old one. */
  reread: boolean;
};

const CHECK_AFTER_MS = 600;
/** So often one save starts again because something else of the item was changed meanwhile. */
const MAX_TRIES = 3;

const choiceOf = (setting: PayItemSetting): Choice => ({
  way: setting.pay_group_id && setting.calculation_inherited ? 'AS_COMPANY' : setting.calculation,
  parts: setting.pay_group_id && setting.calculation_inherited ? [] : (setting.formula?.parts ?? []),
  paid: setting.kind !== 'ADDITION' || (setting.pay_group_id && setting.payment_way_inherited) ? null : waysInForce(setting),
});

/** Saving it would change something: a formula that is not used does not count. */
const differs = (now: Choice, saved: Choice) => now.way !== saved.way || (now.way === 'FORMULA' && !sameParts(now.parts, saved.parts)) || !sameWays(now.paid, saved.paid);

/**
 * A newer state of the server under what was chosen here. The choice stays, but for a formula this page only shows: nobody can have
 * written it here, so it is always the stored one of now.
 */
const onNewer = (setting: PayItemSetting, choice: Choice): Partial<Scope> => ({ setting, choice: isBeyondField(choice.parts) ? { ...choice, parts: choiceOf(setting).parts } : choice });

/**
 * What is stated after the change; the switch stays as it is. A pay group always states the one of an addition or a deduction, also
 * while it is locked: left out it is refused. An allowance has none there.
 */
function inputOf(setting: PayItemSetting, { way, parts, paid }: Choice): PayItemSettingInput {
  return {
    expected_version: setting.version,
    ...(!setting.pay_group_id ? { enabled: setting.enabled } : setting.kind === 'ALLOWANCE' ? {} : { enabled: setting.enabled_inherited ? null : setting.enabled }),
    ...(setting.kind === 'ADDITION' ? waysInput(paid) : { payment_way: setting.payment_way_inherited ? null : setting.payment_way }),
    calculation: way === 'AS_COMPANY' || way === '' ? null : way,
    formula: way === 'FORMULA' ? [...parts] : null,
  };
}

/** Everything that is stated now, as it would be sent again. */
export const settingAsStated = (setting: PayItemSetting): PayItemSettingInput => inputOf(setting, choiceOf(setting));

/** The refusal of a formula as its problems; empty when it is about something else. */
function refusedFormula({ details }: ApiFailure, groupName: (id: string) => string | undefined): FormulaProblem[] {
  const after = (prefix: string) => details.flatMap(({ field }) => (field.startsWith(prefix) ? [field.slice(prefix.length)] : []));
  return details.flatMap(({ field, code }): FormulaProblem[] => {
    const place = /^formula(?:\.(\d+))?$/.exec(field);
    if (!place) return [];
    const problem: FormulaProblem = { code: code as FormulaProblemCode, at: place[1] === undefined ? null : Number(place[1]) };
    return [code === 'CIRCLE' ? { ...problem, items: after('circle:'), group: after('pay_group:').map(groupName)[0] } : problem];
  });
}

/**
 * The words of a formula. A new allowance has none of its own yet: those of another one are the same but for that one itself,
 * which its own formula does not offer.
 */
function useFormulaWords(item: PayItem | null, items: readonly PayItem[], kind: PayItemKind) {
  const client = useApiClient();
  const [other] = useState(() => items.find(({ source, joined_into }) => source !== 'CONTRACT' && !joined_into));
  const from = item ?? other;
  return useApiLoad<FormulaWords>(async () => {
    if (kind !== 'ALLOWANCE') return { data: { variables: [], items: [], max_parts: 0, max_depth: 0 }, response: new Response() };
    const answer = await payrollApi.formulaWords(client, 'ALLOWANCE', from?.code ?? '');
    if (!answer.data || item || !from || from.stopped_at) return answer;
    return { ...answer, data: { ...answer.data, items: [...answer.data.items, { code: from.code, name_ar: from.name_ar, name_en: from.name_en ?? from.name_ar }] } };
  }, [client, kind, item?.code, from?.code]);
}

/** Of an allowance or an addition. */
export function useItemValue(item: PayItem | null, items: readonly PayItem[], kind: 'ALLOWANCE' | 'ADDITION' = 'ALLOWANCE') {
  const client = useApiClient();
  const { state: words, reload: reloadWords } = useFormulaWords(item, items, kind);
  const [scope, setScope] = useState(WHOLE_COMPANY);
  const [scopes, setScopes] = useState<Record<string, Scope>>(() => ({
    [WHOLE_COMPANY]: { status: item ? 'loading' : 'ready', setting: null, choice: kind === 'ADDITION' ? NEW_ADDITION : NO_CHOICE },
  }));
  const [answer, setAnswer] = useState<Answer | null>(null);
  /** "Save" was pressed: what is missing is said. */
  const [asked, setAsked] = useState(false);
  const now: Scope = scopes[scope] ?? { status: 'loading', setting: null, choice: NO_CHOICE };
  const code = item?.code ?? null;
  /** The scope whose last change had no answer: what the server has is read again before the next one. `unknown`: it may have been saved. */
  const [doubt, setDoubt] = useState<{ scope: string; unknown: boolean } | null>(null);

  const change = (key: string, next: Partial<Scope>) => setScopes((before) => ({ ...before, [key]: { ...(before[key] ?? { status: 'loading', setting: null, choice: NO_CHOICE }), ...next } }));
  const waiting = now.status === 'loading' && code !== null;
  useEffect(() => {
    if (!waiting || code === null) return;
    let current = true;
    void readSetting(client, kind, code, scope).then((read) => {
      if (!current) return;
      if (read.ok) change(scope, { status: 'ready', setting: read.data, choice: choiceOf(read.data) });
      else change(scope, { status: 'failed', failure: read.failure });
    });
    return () => {
      current = false;
    };
  }, [client, kind, code, scope, waiting]);

  const byCode = useMemo(() => new Map(items.map((one) => [one.code, { name_ar: one.name_ar, name_en: one.name_en ?? one.name_ar }])), [items]);
  const known: Vocabulary | null = words.status === 'ready' ? { words: words.data, own: code, items: byCode } : null;

  const keyOf = (key: string, parts: readonly FormulaPart[]) => JSON.stringify([key, parts]);
  const key = keyOf(scope, now.choice.parts);
  const local = known && now.choice.way === 'FORMULA' ? problemsOf(now.choice.parts, known) : [];
  const toCheck = code !== null && known !== null && now.choice.way === 'FORMULA' && local.length === 0 && answer?.key !== key;
  // The server has the last word, and it alone sees a circle; asked once the typing rests.
  useEffect(() => {
    if (!toCheck || code === null) return;
    let current = true;
    const timer = setTimeout(() => {
      const [, parts] = JSON.parse(key) as [string, FormulaPart[]];
      void callApi(() => payrollApi.checkFormula(client, 'ALLOWANCE', code, { pay_group_id: scope || null, parts })).then((outcome) => {
        if (!current) return;
        setAnswer(outcome.ok ? { key, problems: outcome.data.problems.map((problem) => ({ code: problem.code, at: problem.at, items: problem.items })) } : { key, problems: [], failed: true });
      });
    }, CHECK_AFTER_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [toCheck, client, code, key, scope]);

  const said = answer?.key === key ? answer : null;

  /** False when something is missing or wrong here; the first place of it is then on the screen. */
  function check(): boolean {
    setAsked(true);
    for (const [one, { status, setting, choice }] of Object.entries(scopes)) {
      // A stored formula nobody touched does not stand in the way, also when an item of it was turned off since.
      if (status !== 'ready' || (choice.way !== '' && choice.way !== 'FORMULA') || (setting && !differs(choice, choiceOf(setting)))) continue;
      const bad = choice.way === '' || !known || problemsOf(choice.parts, known).length > 0 || (answer?.key === keyOf(one, choice.parts) && answer.problems.length > 0);
      if (bad) {
        setScope(one);
        return false;
      }
    }
    return true;
  }

  /** Saves what was changed, the company first. `saved` = the item as it is now, which may be a new one. */
  async function save(saved: PayItem, groupName: (id: string) => string | undefined): Promise<SavedValue> {
    let after = saved;
    let changed = false;
    let reread = false;
    const ended = (outcome: ValueOutcome): SavedValue => ({ ...outcome, changed, after, reread });
    const missing = (failure: ApiFailure) => failure.code === 'NOT_FOUND';
    /** `from`: the version it was saved over. */
    const keep = (one: string, setting: PayItemSetting, isNew: boolean, from: number) => {
      changed ||= isNew;
      change(one, { setting, choice: choiceOf(setting) });
      if (one !== WHOLE_COMPANY) return;
      reread ||= isHousing(after) && from !== after.version;
      after = { ...after, calculation: setting.calculation, ...(isHousing(after) ? { version: setting.version } : {}) };
      // A pay group that follows the company has another formula now; what was chosen for a group here stays.
      if (isNew) setScopes((before) => Object.fromEntries(Object.entries(before).map(([key, other]) => [key, key !== one && other.setting && !differs(other.choice, choiceOf(other.setting)) ? { ...other, status: 'loading' as const } : other])));
    };
    for (const [one, { status, setting: kept, choice }] of Object.entries(scopes)) {
      if (status !== 'ready') continue;
      const unclear = doubt?.scope === one;
      // What nobody touched here is never sent, or it would take back what somebody else saved meanwhile.
      if (kept ? !unclear && !differs(choice, choiceOf(kept)) : choice.way !== 'FORMULA' && sameWays(choice.paid, kind === 'ADDITION' ? START_WAYS : null)) continue;
      // Housing has one version for its description and its setting, and the description was saved a moment ago: read again.
      const described = one === WHOLE_COMPANY && isHousing(saved) && kept !== null && kept.version !== saved.version;
      let setting = unclear || described ? null : kept;
      if (!setting) {
        const read = await readSetting(client, kind, saved.code, one);
        if (!read.ok) return ended(missing(read.failure) ? { kind: 'missing', failure: read.failure } : { kind: unclear ? 'unknown' : 'notSaved' });
        setting = read.data;
        setDoubt(null);
        // The version also counts the switch, the way of paying and the description of housing: those are no news here.
        const moved = !kept || differs(choiceOf(kept), choiceOf(setting));
        if (!differs(choice, choiceOf(setting))) {
          keep(one, setting, moved, setting.version);
          continue;
        }
        change(one, onNewer(setting, choice));
        if (kept && moved) {
          setScope(one);
          return ended({ kind: 'stale' });
        }
      }
      for (let tries = 1; ; tries += 1) {
        const input = inputOf(setting, choice);
        const outcome = await callApi(() => payrollApi.setPayItemSetting(client, kind, saved.code, one || null, input));
        if (outcome.ok) {
          keep(one, outcome.data, true, setting.version);
          break;
        }
        const { failure } = outcome;
        const problems = refusedFormula(failure, groupName);
        setScope(one);
        if (problems.length > 0) {
          setAnswer({ key: keyOf(one, choice.parts), problems });
          return ended({ kind: 'atField' });
        }
        if (missing(failure)) return ended({ kind: 'missing', failure });
        const stale = failure.details.some((detail) => detail.code === 'STALE_VERSION');
        const unsure = ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);
        if (!stale && !unsure) return ended({ kind: 'refused', failure });
        const read = await readSetting(client, kind, saved.code, one);
        setDoubt(read.ok ? null : { scope: one, unknown: !stale && !missing(read.failure) });
        if (!read.ok) return ended(missing(read.failure) ? { kind: 'missing', failure: read.failure } : { kind: stale ? 'stale' : 'unknown' });
        if (!differs(choice, choiceOf(read.data))) {
          keep(one, read.data, true, setting.version);
          break;
        }
        // What was chosen here stays; the next try starts from the state of now.
        change(one, onNewer(read.data, choice));
        if (differs(choiceOf(setting), choiceOf(read.data))) return ended({ kind: 'stale' });
        // Something else of it was changed, such as the description of housing: that stays, and this is saved over it.
        if (!stale || tries === MAX_TRIES) return ended({ kind: 'notSaved' });
        setting = read.data;
      }
    }
    return ended({ kind: 'saved', item: after });
  }

  /** The item is gone: what was chosen for the company is for a new one. A pay group can only be set for an item that is there. */
  function startAnew() {
    setScope(WHOLE_COMPANY);
    setDoubt(null);
    setScopes(({ [WHOLE_COMPANY]: company }) => ({ [WHOLE_COMPANY]: { status: 'ready', setting: null, choice: company?.choice ?? NO_CHOICE } }));
  }

  /** Somebody else changed the item: what nobody touched here is read again, so that the form shows it as it is now. */
  function refresh() {
    setScopes((before) => Object.fromEntries(Object.entries(before).map(([one, kept]) => [one, kept.setting && !differs(kept.choice, choiceOf(kept.setting)) ? { ...kept, status: 'loading' as const } : kept])));
  }

  return {
    startAnew,
    refresh,
    scope,
    setScope,
    now,
    /** What is saved for the whole company; null while it was not read. */
    company: scopes[WHOLE_COMPANY]?.setting ?? null,
    known,
    wordsFailure: words.status === 'failed' ? words.failure : null,
    reloadWords,
    retry: () => change(scope, { status: 'loading' }),
    choose: (next: Partial<Choice>) => change(scope, { choice: { ...now.choice, ...next } }),
    problems: local.length > 0 ? local : (said?.problems ?? []),
    /** The server could not be asked about the formula on the screen. */
    unchecked: said?.failed === true,
    asked,
    isBad: asked && !(now.setting && !differs(now.choice, choiceOf(now.setting))) && (now.choice.way === '' || local.length > 0 || (said?.problems.length ?? 0) > 0),
    /** The last change had no answer, and what the server has could not be read since: nobody knows whether it was saved. */
    unknown: doubt?.unknown === true,
    /** Something is chosen here that is not saved, for the company or a pay group. */
    unsaved: Object.values(scopes).some(({ setting, choice }) => (setting ? differs(choice, choiceOf(setting)) : kind === 'ADDITION' ? !sameWays(choice.paid, START_WAYS) : choice.way !== '')),
    changedScopes: Object.entries(scopes).flatMap(([one, { setting, choice }]) => (setting && differs(choice, choiceOf(setting)) ? [one] : [])),
    check,
    save,
  };
}
export type ItemValue = ReturnType<typeof useItemValue>;

const readSetting = (client: ApiClient, kind: PayItemKind, code: string, scope: string) => callApi(() => payrollApi.payItemSetting(client, kind, code, scope || null));
