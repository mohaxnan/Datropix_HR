import { useEffect, useId, useRef, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { FormulaField, FormulaNotes, FormulaSentence } from '@/modules/payroll/formula/FormulaField';
import { type FormulaPart, type Vocabulary, aroundHead, headOf, isolated, problemsOf, restOf, sameParts, withNamesApart } from '@/modules/payroll/formula/formulaModel';
import { useFormulaNames } from '@/modules/payroll/formula/useFormulaNames';
import { formatDaysX100 } from '@/modules/leave/leaveModel';
import { formatSar } from '@/modules/payroll/payrollModel';
import { eosApi } from '../eosApi';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { ExampleAmounts } from './ExampleAmounts';
import { type Said, SaidLine } from './SettingParts';
import { type FormulaKind, type FormulaSample, type FormulaVersion, type GroupFormulas, type SettlementFormulaBase, type SettlementFormulaInput, type SettlementFormulaPreview, type SettlementFormulaPreviewInput, type SettlementFormulas, allowancesOf, formulaStands, lastOf, nextAfter, saveAndLook, versionOn, versionsOf } from './settingsModel';

const ASK_AFTER_MS = 600;
type Way = 'RULES' | 'FORMULA';
/** What the server refuses about the formula itself. */
const REFUSED = ['BELOW_LEGAL_MINIMUM', 'CANNOT_BE_WORKED_OUT', 'NOTHING_TO_END'] as const;

/**
 * One formula of a pay group. Without one the company's rules pay. What is saved is a version from a day on; none is ever changed.
 * The server says what the formula gives, and whether it is below the law or below the company's rules: nothing is worked out here.
 */
export function FormulaCard({
  base,
  group,
  off,
  mayChange,
  disabled,
  onSaving,
  onDirty,
  onNow,
  onGroup,
}: {
  base: SettlementFormulaBase;
  group: GroupFormulas;
  /** The allowances that saved formulas name and that are switched off, with their names. */
  off: Vocabulary['items'];
  mayChange: boolean;
  /** Something on the page is being saved. */
  disabled: boolean;
  onSaving: (saving: boolean) => void;
  onDirty: (card: string, dirty: boolean) => void;
  /** Everything was read again. */
  onNow: (now: SettlementFormulas) => void;
  /** It was saved: the group as it is now. */
  onGroup: (now: GroupFormulas) => void;
}) {
  const { t, i18n } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const pick = usePick();
  const id = useId();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  const kind = base.formula;
  // As in the approved prototype: the long ones open and close.
  const folds = kind !== 'LEAVE_BALANCE';
  const versions = versionsOf(group, kind);
  const [from, setFrom] = useState(today);
  // What is changed is what would count on that day: also a version of a later day can be replaced or ended.
  const onDay = versionOn(versions, from || today);
  const standing = onDay?.stated ?? null;
  const stated = standing?.parts ?? null;
  /** Without a formula of its own the card opens on that of the rules, to be changed: as long as it stands as it is, nothing is to be saved. */
  const [way, setWay] = useState<Way>('FORMULA');
  const [parts, setParts] = useState<readonly FormulaPart[]>(stated ?? base.rules_formula.parts);
  // Another day was chosen, or the page was read again: where nothing was written the card shows what stands now, so an older formula is
  // never saved unasked. What was written stays.
  const stands = stated ?? base.rules_formula.parts;
  /** Of a formula that is "wage × the rest of the rules" the box holds the wage alone, and the sentence says all of it. Any other stands in the box whole. */
  const rest = restOf(base.rules_formula.parts);
  const [inWhole, setInWhole] = useState(() => headOf(stands, rest) === null);
  /** The wage as it is being written, with what it made of the formula: it may have no brackets to be found by yet. */
  const [written, setWritten] = useState<{ head: readonly FormulaPart[]; rest: readonly FormulaPart[]; parts: readonly FormulaPart[] } | null>(null);
  const [seen, setSeen] = useState({ parts: stands, own: stated !== null });
  if (seen.own !== (stated !== null) || !sameParts(seen.parts, stands)) {
    setSeen({ parts: stands, own: stated !== null });
    if (way === 'FORMULA' ? sameParts(parts, seen.parts) : !seen.own || !stated) {
      setParts(stands);
      setInWhole(headOf(stands, rest) === null);
      if (stated) setWay('FORMULA');
    }
  }
  const [saving, setSaving] = useState(false);
  const [said, setSaid] = useState<Said>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The last try had no answer: this very request may have been stored. */
  const [doubt, setDoubt] = useState<SettlementFormulaInput | null>(null);
  /** Letters were dropped from the field, perhaps by the very press on "save". */
  const dropped = useRef(false);
  const section = useRef<HTMLElement>(null);
  /** What each allowance is in the example, in halalas; none: 0. */
  const [amounts, setAmounts] = useState<Readonly<Record<string, number>>>({});

  const known: Vocabulary = { words: base.words, own: null, items: off };
  const shown = way === 'FORMULA' ? parts : base.rules_formula.parts;
  const changed = way === 'FORMULA' ? !sameParts(parts, stands) : stated !== null;
  /** What stands in the card is what the rules give. */
  const asRules = way === 'RULES' || (!stated && !changed);
  const inForce = versionOn(versions, today);
  const later = nextAfter(versions, today);
  const head = inWhole || !rest ? null : written?.parts === parts && sameParts(written.rest, rest) ? written.head : headOf(parts, rest);
  const frame = head && rest ? aroundHead(head, rest) : null;
  /** The place in the box; what is wrong outside of it is said without one. */
  const inBox = <P extends { at: number | null }>(problem: P): P => {
    if (!head || !frame || problem.at === null) return problem;
    const at = problem.at - frame.before.length;
    return { ...problem, at: at >= 0 && at < head.length ? at : null };
  };
  // The wage must stand by itself: brackets that close what is around it would change the rest.
  const alone = way === 'FORMULA' && head ? problemsOf(head, known) : [];
  const local = way !== 'FORMULA' ? [] : alone.length > 0 ? alone : problemsOf(parts, known).map(inBox);
  const named = allowancesOf(shown);
  const sample = named.map((code) => ({ code, amount: amounts[code] ?? 0 }));
  // The rules are shown as they are today, so their example is of today too.
  const { answer, asking, failed } = usePreview(kind, shown, asRules ? '' : from, sample.length > 0 ? { ...base.sample, allowances: sample } : null, local.length === 0);
  // What is saved counts for whoever still has the allowance: only a new version cannot name it.
  const stays = changed ? [] : named.flatMap((code) => off.get(code) ?? []);
  const problems = local.length > 0 ? local.filter(({ code }) => stays.length === 0 || code !== 'ITEM_OFF') : (answer?.problems ?? []).map(({ at, code }) => inBox({ at, code }));
  const blocked = way === 'FORMULA' && (problems.length > 0 || asking || (answer !== null && !answer.valid));
  const until = nextAfter(versions, from);
  const replaced = versions.some(({ effective_from }) => effective_from === from);

  useEffect(() => {
    onDirty(kind, changed);
    return () => onDirty(kind, false);
  }, [onDirty, kind, changed]);

  function touch() {
    setSaid(null);
    setFailure(null);
  }

  async function save() {
    if (dropped.current) {
      // Said under the field; the next press saves what stands there.
      dropped.current = false;
      return;
    }
    touch();
    const wanted: SettlementFormulaInput = { formula: kind, effective_from: from, parts: way === 'FORMULA' ? [...parts] : null, expected_last_id: lastOf(versions)?.id ?? null };
    const again = doubt !== null && doubt.effective_from === wanted.effective_from && JSON.stringify(doubt.parts) === JSON.stringify(wanted.parts) ? doubt : null;
    const body = again ?? wanted;
    setSaving(true);
    onSaving(true);
    let saved: GroupFormulas | null = null;
    const outcome = await saveAndLook<SettlementFormulas | null>(
      async () => {
        const sent = await callApi(() => eosApi.saveFormula(client, group.pay_group_id, body));
        if (sent.ok) saved = sent.data;
        return sent.ok ? { ok: true, data: null } : sent;
      },
      () => callApi(() => eosApi.formulas(client)),
      (now) => now !== null && formulaStands(now, group.pay_group_id, body),
      again !== null,
    );
    setSaving(false);
    onSaving(false);
    setDoubt(outcome.kind === 'unknown' ? body : null);
    if (outcome.kind === 'refused') {
      const code = REFUSED.find((one) => outcome.failure.details.some((detail) => detail.field === 'parts' && detail.code === one));
      if (code) setSaid({ tone: 'danger', text: t(`settings.formula.refused.${code}`) });
      else setFailure(outcome.failure);
      return;
    }
    if (saved) onGroup(saved);
    else if (outcome.now) onNow(outcome.now);
    const tone = outcome.kind === 'saved' ? 'success' : 'warning';
    setSaid({ tone, text: outcome.kind === 'saved' ? t(`settings.formula.saved.${way}`, { date: dates.civil(from) }) : t(`settings.formula.${outcome.kind}${outcome.now ? '' : 'Unread'}`) });
  }

  const busy = disabled || saving;
  const preview =
    local.length > 0 || problems.length > 0 ? null : (
      <>
        <PreviewText kind={kind} known={known} named={named} article={base.article} byRules={asRules} answer={answer} asking={asking} />
        {named.length > 0 ? <ExampleAmounts known={known} codes={named} amounts={amounts} onChange={(code, amount) => setAmounts((before) => ({ ...before, [code]: amount }))} /> : null}
      </>
    );
  return (
    <section ref={section} aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 md:px-6">
      <div>
        <h3 id={id} className="text-base font-semibold">
          {t(`settings.formula.title.${kind}`)}
        </h3>
        <p className="text-sm text-muted-foreground">{t(`settings.formula.about.${kind}`)}</p>
        <p className="mt-2 text-sm" data-in-force="">
          <span className="text-muted-foreground">{t('settings.formula.today')}</span>{' '}
          <strong className="font-semibold">{inForce?.stated ? t('settings.formula.todayOwn', { date: dates.civil(inForce.effective_from) }) : t('settings.formula.ways.RULES')}</strong>
          {/* Only while the box holds what the line names; on another day it holds what counts from then on. */}
          {!inForce?.stated && asRules && !changed && mayChange ? <span className="text-muted-foreground"> {t('settings.formula.todayRules')}</span> : null}
          {onDay && onDay.id !== inForce?.id && !changed ? <span> {t('settings.formula.shownFrom', { date: dates.civil(onDay.effective_from) })}</span> : null}
          {later && (!onDay || onDay.effective_from < later) ? <span> {t('settings.formula.laterFrom', { date: dates.civil(later) })}</span> : null}
        </p>
      </div>
      <Field label={t('settings.formula.way')} required>
        {(control) => (
          <Select
            {...control}
            className="max-w-sm max-md:h-11"
            disabled={!mayChange || busy}
            value={way}
            onChange={({ target }) => {
              touch();
              dropped.current = false;
              setWay(target.value as Way);
            }}
          >
            <option value="RULES">{t('settings.formula.ways.RULES')}</option>
            <option value="FORMULA">{t('settings.formula.ways.FORMULA')}</option>
          </Select>
        )}
      </Field>
      {way === 'FORMULA' && mayChange ? (
        <FormulaField
          key={head ? 'wage' : 'whole'}
          label={t('settings.formula.label')}
          known={known}
          value={head ?? parts}
          frame={frame}
          problems={problems}
          checking={failed ? t('settings.formula.unchecked') : null}
          shown={changed && !asking && local.length === 0}
          disabled={busy}
          whole
          foldable={folds}
          unfolded={head !== null}
          notes={false}
          onDropped={(now) => (dropped.current = now)}
          onChange={(next) => {
            touch();
            if (!head || !rest) return setParts(next);
            const around = aroundHead(next, rest);
            // Back to what stands, also where that has brackets of its own: then nothing is changed.
            const back = headOf(stands, rest);
            const made = back && sameParts(next, back) ? stands : [...around.before, ...next, ...around.after];
            setWritten({ head: next, rest, parts: made });
            setParts(made);
          }}
        />
      ) : (
        <>
          <FormulaSentence
            foldable={folds}
            title={asRules ? t('settings.formula.rulesAs') : undefined}
            text={withNamesApart(asRules ? base.rules_formula.sentence[language] : (standing?.sentence[language] ?? ''), language)}
          />
        </>
      )}
      {stays.length > 0 ? <InlineMessage>{t('settings.formula.off.stays', { names: stays.map((one) => pick(one.name_ar, one.name_en)).join(t('settings.formula.sample.and')) })}</InlineMessage> : null}
      {way === 'FORMULA' && mayChange && head ? (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="self-start max-md:h-11"
          disabled={busy || alone.length > 0}
          onClick={() => {
            setInWhole(true);
            requestAnimationFrame(() => section.current?.querySelector<HTMLElement>('[data-formula] input')?.focus());
          }}
        >
          {t('settings.formula.editWhole')}
        </Button>
      ) : null}
      {changed ? preview : null}
      {mayChange && changed && from && (replaced || from !== today) ? (
        <InlineMessage tone={replaced ? 'warning' : 'info'}>
          <p>{t(replaced ? 'settings.formula.replaces' : 'settings.formula.standsThen', { date: dates.civil(from) })}</p>
          <p className="wrap-anywhere">{standing ? withNamesApart(standing.sentence[language], language) : t('settings.formula.ways.RULES')}</p>
        </InlineMessage>
      ) : null}
      {mayChange && until && from && changed ? <InlineMessage tone="warning">{t('settings.formula.until', { date: dates.civil(until) })}</InlineMessage> : null}
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <SaidLine said={said} />
      {mayChange ? (
        <Button type="button" className="self-start max-md:h-11" disabled={!changed || blocked || busy || !from} onClick={() => void save()}>
          {t(saving ? 'settings.saving' : 'settings.save')}
        </Button>
      ) : null}
      <details className="text-sm">
        <summary className="cursor-pointer text-muted-foreground max-md:py-3">
          {t(mayChange ? 'settings.formula.more' : 'settings.formula.moreRead')}
          {changed ? ` — ${from ? t('settings.formula.counts', { date: dates.civil(from) }) : t('settings.formula.pickDay')}` : versions.length > 0 ? ` — ${t('settings.formula.versions', { count: versions.length })}` : null}
        </summary>
        <div className="mt-3 flex flex-col gap-3">
          {changed ? null : preview}
          {way === 'FORMULA' ? <FormulaNotes known={known} parts={shown} /> : null}
          {mayChange ? (
            <Field label={t('settings.formula.from')} hint={t('settings.formula.fromHint')} required>
              {(control) => (
                <Input
                  {...control}
                  type="date"
                  className="max-w-sm max-md:h-11"
                  disabled={busy}
                  value={from}
                  onChange={({ target }) => {
                    touch();
                    setFrom(target.value);
                  }}
                />
              )}
            </Field>
          ) : null}
          {versions.length > 0 ? <Versions versions={versions} today={today} /> : null}
        </div>
      </details>
    </section>
  );
}

/** What the server says about these parts and this day, asked once the typing rests. An answer about others is never shown. */
function usePreview(formula: FormulaKind, parts: readonly FormulaPart[], from: string, sample: FormulaSample | null, ask: boolean) {
  const client = useApiClient();
  const [got, setGot] = useState<{ key: string; answer: SettlementFormulaPreview | null } | null>(null);
  const key = JSON.stringify({ formula, parts, effective_from: from || null, ...(sample ? { sample } : {}) });
  const first = useRef(true);
  const need = ask && got?.key !== key;
  useEffect(() => {
    if (!need) return;
    let current = true;
    const timer = setTimeout(
      () => {
        void callApi(() => eosApi.previewFormula(client, JSON.parse(key) as SettlementFormulaPreviewInput)).then((outcome) => {
          if (current) setGot({ key, answer: outcome.ok ? outcome.data : null });
        });
      },
      first.current ? 0 : ASK_AFTER_MS,
    );
    first.current = false;
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [need, client, key]);
  const mine = ask && got?.key === key ? got : null;
  return { answer: mine?.answer ?? null, asking: need, failed: mine !== null && mine.answer === null };
}

/** The numbers of an example or of a case, in words. */
function useSampleText(kind: FormulaKind, known: Vocabulary, named: readonly string[]) {
  const { t } = useEosTranslation();
  const names = useFormulaNames(known);
  return (sample: FormulaSample) =>
    [
      t('settings.formula.sample.wage', { wage: formatSar(sample.monthly_wage), basic: formatSar(sample.basic_salary) }),
      // One that the formula names and the case does not have counts 0: often that is why it gives too little.
      ...named.map((code) => t('settings.formula.sample.allowance', { name: isolated(names.nameOf({ type: 'ITEM', code })), amount: formatSar(sample.allowances?.find((one) => one.code === code)?.amount ?? 0) })),
      t('settings.formula.sample.service', { days: sample.service_days.toLocaleString('en-US') }),
      ...(kind === 'LEAVE_BALANCE' ? [t('settings.formula.sample.leave', { days: formatDaysX100(sample.leave_days_x100 ?? 0) })] : []),
      ...(kind === 'ART_77' ? [sample.fixed_term ? t('settings.formula.sample.fixed', { days: sample.remaining_contract_days ?? 0 }) : t('settings.formula.sample.open')] : []),
    ].join(t('settings.formula.sample.and'));
}

function PreviewText({ kind, known, named, article, byRules, answer, asking }: { kind: FormulaKind; known: Vocabulary; /** The allowances of the formula. */ named: readonly string[]; article: string; byRules: boolean; answer: SettlementFormulaPreview | null; asking: boolean }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const sampleText = useSampleText(kind, known, named);
  if (!answer) return asking ? <p role="status" className="text-sm text-muted-foreground">{t('settings.formula.asking')}</p> : null;
  const { below_law: law, below_rules: rules, example } = answer;
  return (
    <div className="flex flex-col gap-2 text-sm" data-preview="">
      {example ? (
        <p>
          {t('settings.formula.example', { sample: sampleText(example.sample) })}{' '}
          {byRules ? (
            <strong>
              <Money halalas={example.by_rules} unit />
            </strong>
          ) : example.amount === null ? (
            <>
              {pick(example.problem_ar ?? '', example.problem_en ?? '')} {t('settings.formula.rulesPay')}{' '}
              <strong>
                <Money halalas={example.paid} unit />
              </strong>
            </>
          ) : (
            <>
              {t('settings.formula.gives')}{' '}
              <strong>
                <Money halalas={example.amount} unit />
              </strong>
              {example.raised ? (
                <>
                  {' '}
                  {t('settings.formula.but')}{' '}
                  <strong>
                    <Money halalas={example.by_rules} unit />
                  </strong>
                </>
              ) : null}
            </>
          )}
        </p>
      ) : null}
      {!byRules && law ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-medium">{law.amount === null ? t('settings.formula.cannot') : t('settings.formula.belowLaw', { article })}</p>
          <p>
            {t('settings.formula.case', { sample: sampleText(law.sample) })}{' '}
            {law.amount === null ? (law.problem ? t(`settings.formula.stop.${law.problem}`) : null) : t('settings.formula.instead', { amount: formatSar(law.amount), least: formatSar(law.least) })}
          </p>
        </InlineMessage>
      ) : !byRules && rules ? (
        <InlineMessage tone="warning">
          <p className="font-medium">{t('settings.formula.belowRules')}</p>
          <p>
            {t('settings.formula.case', { sample: sampleText(rules.sample) })}{' '}
            {rules.amount === null ? (rules.problem ? t(`settings.formula.stop.${rules.problem}`) : null) : t('settings.formula.instead', { amount: formatSar(rules.amount), least: formatSar(rules.least) })}
          </p>
        </InlineMessage>
      ) : null}
    </div>
  );
}

/** Every version, the newest day first. */
function Versions({ versions, today }: { versions: readonly FormulaVersion[]; today: string }) {
  const { t, i18n } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  return (
    <div>
      <p className="font-medium">{t('settings.formula.versions', { count: versions.length })}</p>
      <ol className="mt-2 flex flex-col divide-y divide-border">
        {[...versions].reverse().map((version) => (
          <li key={version.id} className="flex flex-col gap-1 py-2">
            <p className="font-medium">
              {t('settings.formula.version', { date: dates.civil(version.effective_from) })}
              {version.in_force ? ` (${t('settings.formula.inForce')})` : version.replaced ? ` (${t('settings.formula.replaced')})` : version.effective_from > today ? ` (${t('settings.formula.later')})` : ''}
            </p>
            <p className="wrap-anywhere">{version.stated ? withNamesApart(version.stated.sentence[language], language) : t('settings.formula.rulesAgain')}</p>
            <p className="text-xs text-muted-foreground">
              {t(version.created_by ? 'adjust.by' : 'adjust.byUnknown', { name: version.created_by ? pick(version.created_by.full_name_ar, version.created_by.full_name_en) : '', at: dates.instant(version.created_at) })}
            </p>
          </li>
        ))}
      </ol>
    </div>
  );
}
