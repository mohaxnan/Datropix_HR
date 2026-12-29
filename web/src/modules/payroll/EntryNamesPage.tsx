import { PencilIcon, TagsIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FilterTabs, FormDialog, TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { nameContains, nameKey, nameProblem } from './entryName';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import { ENTRY_TYPES, entryServerErrors } from './payrollModel';
import { JoinNamesDialog } from './JoinNamesDialog';
import { BasisFields, MAX_BASIS_NOTE, basisOf, basisPatch } from './NameBasis';
import type { CompanyEntryName, EntryNamesJoined } from './payrollTypes';
import { tdClasses, thClasses, useLineLabel } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

type Shown = 'current' | 'stopped';
type Task = { what: 'edit' | 'stop' | 'resume' | 'join'; name: CompanyEntryName; /** Joining: the name that is meant already. */ into?: string };

/**
 * `/payroll/names` — the names this company wrote for additions and deductions (T-0170): change one, stop
 * it, use it again, join two that mean the same, and record what allows a deduction. The server never deletes
 * a name and never changes its kind.
 */
export function EntryNamesPage() {
  const { t } = usePayrollTranslation();
  return (
    <>
      <PageHeader title={t('names.title')} subtitle={t('names.subtitle')} />
      <EntryNames />
    </>
  );
}

/** The names themselves; with `kind` those of one kind only, in cards, for the payroll settings (T-0280 S1). */
export function EntryNames({ kind }: { kind?: 'ADDITION' | 'DEDUCTION' }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.companyNames(client), [client]);
  const [shown, setShown] = useState<Shown>('current');
  const [search, setSearch] = useState('');
  const [task, setTask] = useState<Task | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);

  // After a stop the row leaves the list, and the button that had the focus with it.
  useEffect(() => {
    if (done) doneRef.current?.focus();
  }, [done]);

  function open(next: Task) {
    setDone(null);
    setTask(next);
  }

  /** Two names are one now: names that went into the first one before follow it. */
  function joined({ from, into, runs_to_calculate }: EntryNamesJoined) {
    if (state.status === 'ready') {
      const items = state.data.items.map((item) =>
        item.code === from.code ? from : item.code === into.code ? into : item.joined_into === from.code ? { ...item, joined_into: into.code } : item,
      );
      setData({ items });
    }
    setTask(null);
    setDone(
      [t('join.done', { from: from.name_ar, into: into.name_ar }), runs_to_calculate > 0 ? t('join.doneAgain', { n: runs_to_calculate }) : null]
        .filter(Boolean)
        .join(' '),
    );
  }

  function saved(after: CompanyEntryName, message: 'edited' | 'recalc' | 'stopped' | 'resumed') {
    if (state.status === 'ready') setData({ items: state.data.items.map((item) => (item.code === after.code ? after : item)) });
    setTask(null);
    setDone(t(`names.done.${message}`, { name: after.name_ar }));
  }

  const all = state.status === 'ready' ? state.data.items : [];
  const listed = kind ? all.filter((item) => item.kind === kind) : all;
  const key = nameKey(search);
  const found = listed.filter((item) => nameContains(item, key));
  const lists = { current: found.filter((item) => !item.stopped_at), stopped: found.filter((item) => item.stopped_at) };
  const rows = lists[shown];
  /** The names `name` can be joined into: the server takes one of the same kind that is in use. */
  const othersOf = (name: CompanyEntryName) => all.filter((item) => item.code !== name.code && item.kind === name.kind && !item.stopped_at);

  return (
    <>
      <div ref={doneRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none">
        {done ? (
          <InlineMessage tone="success" className="mb-4">
            {done}
          </InlineMessage>
        ) : null}
      </div>
      <div className={kind ? 'flex flex-col rounded-card border border-border bg-card p-4 md:p-6' : 'contents'}>
        {kind ? (
          <div className="mb-4">
            <h2 className="text-lg font-semibold">{t(`paySettings.items.${kind}`)}</h2>
            <p className="text-sm text-muted-foreground">{t('paySettings.items.about')}</p>
          </div>
        ) : null}
        {state.status === 'loading' ? (
          <LoadingState lines={6} />
        ) : state.status === 'failed' ? (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        ) : listed.length === 0 ? (
          <EmptyState
            icon={TagsIcon}
            title={t('names.emptyTitle')}
            description={t('names.empty')}
            action={
              <Button asChild variant="outline">
                <Link href={PAYROLL_PATHS.runs}>{t('names.openRuns')}</Link>
              </Button>
            }
          />
        ) : (
          <>
            <Field label={t('names.search')} className="mb-4 max-w-sm">
              {(control) => <Input {...control} type="search" value={search} onChange={(event) => setSearch(event.target.value)} />}
            </Field>
            <FilterTabs
              label={t('names.filter')}
              tabs={(['current', 'stopped'] as const).map((tab) => ({ key: tab, label: t(`names.${tab}`, { n: lists[tab].length }) }))}
              value={shown}
              onChange={setShown}
            />
            {rows.length > 0 ? (
              <NamesTable rows={rows} all={all} showKind={!kind} mayJoin={(name) => othersOf(name).length > 0} onTask={open} />
            ) : (
              <EmptyState
                icon={TagsIcon}
                title={t('names.noneTitle')}
                description={t(key ? 'names.noneSearch' : shown === 'stopped' ? 'names.noneStopped' : 'names.noneCurrent')}
              />
            )}
            {rows.some((item) => item.kind === 'DEDUCTION') ? (
              <p className="mt-3 max-w-prose text-sm text-muted-foreground">{t('names.basis')}</p>
            ) : null}
          </>
        )}
      </div>
      {state.status === 'ready' ? <ListedNames kind={kind} /> : null}
      {task?.what === 'edit' ? (
        <EditNameDialog
          name={task.name}
          onClose={() => setTask(null)}
          onSaved={(after, renamed) => saved(after, renamed && after.entry_count > 0 ? 'recalc' : 'edited')}
          sameNamed={(typed) => all.find((item) => item.code !== task.name.code && item.kind === task.name.kind && nameKey(item.name_ar) === nameKey(typed))}
          others={othersOf(task.name)}
          onJoin={(into) => setTask({ what: 'join', name: task.name, into })}
        />
      ) : task?.what === 'join' ? (
        <JoinNamesDialog
          name={task.name}
          others={othersOf(task.name)}
          chosen={task.into}
          onClose={() => setTask(null)}
          onJoined={joined}
          onOutdated={() => {
            setTask(null);
            reload();
          }}
        />
      ) : task ? (
        <StopNameDialog
          name={task.name}
          stop={task.what === 'stop'}
          onClose={() => setTask(null)}
          onSaved={(after) => saved(after, task.what === 'stop' ? 'stopped' : 'resumed')}
        />
      ) : null}
    </>
  );
}

function NamesTable({
  rows,
  all,
  showKind,
  mayJoin,
  onTask,
}: {
  rows: readonly CompanyEntryName[];
  /** Every name, to say into which one a joined name went. */
  all: readonly CompanyEntryName[];
  /** false: every row is of one kind, and the page says which. */
  showKind: boolean;
  mayJoin: (name: CompanyEntryName) => boolean;
  onTask: (task: Task) => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  return (
    <TableRegion label={t('names.caption')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('names.caption')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('names.col.name')}</th>
            {showKind ? <th scope="col" className={`${thClasses} max-md:hidden`}>{t('names.col.kind')}</th> : null}
            <th scope="col" className={`${thClasses} max-md:hidden`}>{t('names.col.used')}</th>
            <th scope="col" className={`${thClasses} max-md:hidden`}>{t('names.col.last')}</th>
            <th scope="col" className={thClasses}>{t('names.col.actions')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((name) => {
            const month = name.last_month ? monthLabel(name.last_month) : null;
            const button = (what: Task['what']) => (
              <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => onTask({ what, name })}>
                {what === 'edit' ? <PencilIcon aria-hidden="true" /> : null}
                {t(`names.${what}`)} <span className="sr-only">{name.name_ar}</span>
              </Button>
            );
            return (
              <tr key={name.code} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  <span className="block break-words">
                    <bdi>{name.name_ar}</bdi>
                  </span>
                  <span className="block break-words font-normal text-muted-foreground">
                    {name.name_en ? <bdi lang="en">{name.name_en}</bdi> : t('names.noEnglish')}
                  </span>
                  {name.kind === 'DEDUCTION' && !name.joined_into ? (
                    <span className="block break-words font-normal text-muted-foreground">
                      {name.legal_basis ? t('basis.is', { basis: t(`basis.name.${name.legal_basis}`) }) : t('basis.missing')}
                    </span>
                  ) : null}
                  {/* The columns that a phone has no room for. */}
                  <span className="mt-1 block font-normal text-muted-foreground md:hidden">
                    {showKind ? (
                      <>
                        {t(`kind.${name.kind}`)}
                        <br />
                      </>
                    ) : null}
                    {month ? t('names.usedPhone', { n: name.entry_count, month }) : t('names.notUsed')}
                  </span>
                </th>
                {showKind ? <td className={`${tdClasses} max-md:hidden`}>{t(`kind.${name.kind}`)}</td> : null}
                <td className={`${tdClasses} tabular-nums max-md:hidden`}>{name.entry_count}</td>
                <td className={`${tdClasses} max-md:hidden`}>{month ?? t('names.notUsed')}</td>
                <td className={tdClasses}>
                  {name.joined_into ? (
                    // For good: there is nothing left to do with this name.
                    <p className="text-muted-foreground">
                      {t('join.wentInto', { name: all.find((item) => item.code === name.joined_into)?.name_ar ?? t('join.another') })}
                    </p>
                  ) : (
                    <div className="flex flex-wrap gap-2 max-md:flex-col">
                      {button('edit')}
                      {mayJoin(name) ? button('join') : null}
                      {button(name.stopped_at ? 'resume' : 'stop')}
                    </div>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** The types every company has: shown, so that nobody writes one of them again. */
function ListedNames({ kind }: { kind?: 'ADDITION' | 'DEDUCTION' }) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  return (
    <section aria-labelledby="listed-names" className={kind ? 'mt-7 flex flex-col gap-3 rounded-card border border-border bg-card p-4 md:p-6' : 'mt-8 flex flex-col gap-3'}>
      <div>
        <h2 id="listed-names" className="text-lg font-semibold">
          {t('names.listed.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('names.listed.hint')}</p>
      </div>
      <div className="grid gap-4 sm:grid-cols-2 lg:max-w-3xl">
        {(kind ? [kind] : (['ADDITION', 'DEDUCTION'] as const)).map((kind) => (
          <div key={kind} className="rounded-card border border-border bg-card p-4">
            <h3 id={`listed-${kind}`} className="text-sm font-semibold">
              {t(`names.listed.${kind}`)}
            </h3>
            <ul aria-labelledby={`listed-${kind}`} className="mt-2 flex flex-col gap-1 text-sm">
              {ENTRY_TYPES[kind].map((code) => (
                <li key={code}>{lineLabel(code)}</li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  );
}

/** What a step changes and what it leaves alone, said before it is done. */
function Effect({ changes, keeps }: { changes: string; keeps: string }) {
  const { t } = usePayrollTranslation();
  return (
    <dl className="flex flex-col gap-2 rounded-card border border-border bg-muted p-3 text-sm">
      <div>
        <dt className="font-semibold">{t('names.changes')}</dt>
        <dd>{changes}</dd>
      </div>
      <div>
        <dt className="font-semibold">{t('names.keeps')}</dt>
        <dd>{keeps}</dd>
      </div>
    </dl>
  );
}

const clean = (text: string) => text.trim().replace(/\s+/g, ' ');

function EditNameDialog({
  name,
  onClose,
  onSaved,
  sameNamed,
  others,
  onJoin,
}: {
  name: CompanyEntryName;
  onClose: () => void;
  /** `renamed`: false when only the legal basis changed, which no run shows. */
  onSaved: (after: CompanyEntryName, renamed: boolean) => void;
  /** Another name of the company that reads the same. */
  sameNamed: (typed: string) => CompanyEntryName | undefined;
  others: readonly CompanyEntryName[];
  onJoin: (into: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [nameAr, setNameAr] = useState(name.name_ar);
  const [nameEn, setNameEn] = useState(name.name_en ?? '');
  const [basis, setBasis] = useState(() => basisOf(name));
  const [errors, setErrors] = useState<{ name?: string; name_en?: string; note?: string }>({});
  const [taken, setTaken] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  /** Where this name would go when it means the same as the one that was typed. */
  const twin = taken ? sameNamed(nameAr) : undefined;
  const target = twin && others.find((other) => other.code === (twin.joined_into ?? twin.code));

  async function submit() {
    const next = {
      name: nameProblem(nameAr) ?? undefined,
      name_en: nameEn.trim() ? (nameProblem(nameEn) ?? undefined) : undefined,
      note: basis.basis && [...basis.note.trim()].length > MAX_BASIS_NOTE ? 'basis.noteLong' : undefined,
    };
    setErrors(next);
    setTaken(false);
    if (next.name || next.name_en || next.note) return true;
    // Only what changed is sent; an empty English name removes it.
    const names = {
      ...(clean(nameAr) !== name.name_ar ? { name_ar: clean(nameAr) } : {}),
      ...(clean(nameEn) !== (name.name_en ?? '') ? { name_en: clean(nameEn) } : {}),
    };
    const renamed = Object.keys(names).length > 0;
    const body = { ...names, ...(name.kind === 'DEDUCTION' ? basisPatch(name, basis) : {}) };
    if (Object.keys(body).length === 0) {
      onClose();
      return false;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.updateCompanyName(client, name.code, body));
    if (outcome.ok) {
      onSaved(outcome.data, renamed);
      return false;
    }
    setSaving(false);
    const { details } = outcome.failure;
    const conflict = details.find((detail) => detail.code === 'NAME_TAKEN' || detail.code === 'LISTED_NAME');
    if (conflict) {
      setTaken(conflict.code === 'NAME_TAKEN');
      setErrors({ name: conflict.code === 'NAME_TAKEN' ? 'names.taken' : 'names.listedName' });
      return true;
    }
    const { name: wrong, name_en } = entryServerErrors(details);
    if (wrong || name_en) {
      setErrors({ name: wrong, name_en });
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('names.editTitle', { name: name.name_ar })}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(errors.name || errors.name_en || errors.note)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('names.save')}
    >
      <Field label={t('names.nameLabel')} required error={errors.name ? t(errors.name) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={nameAr}
            onChange={(event) => {
              setNameAr(event.target.value);
              setErrors((prev) => ({ ...prev, name: undefined }));
              setTaken(false);
            }}
          />
        )}
      </Field>
      {target ? (
        <InlineMessage tone="info" role="status">
          <p>{t('names.takenHelp')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => onJoin(target.code)}>
            {t('names.takenJoin', { name: target.name_ar })}
          </Button>
        </InlineMessage>
      ) : twin ? (
        <InlineMessage tone="info" role="status">
          {t('names.takenStopped')}
        </InlineMessage>
      ) : null}
      <Field label={t('names.nameEnLabel')} hint={t('entries.nameEnHint')} error={errors.name_en ? t(errors.name_en) : undefined}>
        {(control) => (
          <Input
            {...control}
            dir="ltr"
            lang="en"
            value={nameEn}
            onChange={(event) => {
              setNameEn(event.target.value);
              setErrors((prev) => ({ ...prev, name_en: undefined }));
            }}
          />
        )}
      </Field>
      {name.kind === 'DEDUCTION' ? (
        <BasisFields
          values={basis}
          error={errors.note ? t(errors.note) : undefined}
          onChange={(next) => {
            setBasis(next);
            setErrors((prev) => ({ ...prev, note: undefined }));
          }}
        />
      ) : null}
      <p className="text-sm text-muted-foreground">{t('names.kindFixed', { kind: t(`kind.${name.kind}`) })}</p>
      <Effect changes={t('names.editChanges')} keeps={t('names.editKeeps')} />
    </FormDialog>
  );
}

function StopNameDialog({
  name,
  stop,
  onClose,
  onSaved,
}: {
  name: CompanyEntryName;
  /** false: use it again. */
  stop: boolean;
  onClose: () => void;
  onSaved: (after: CompanyEntryName) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.updateCompanyName(client, name.code, { stopped: stop }));
    if (outcome.ok) onSaved(outcome.data);
    else {
      setSaving(false);
      setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog
      title={t(stop ? 'names.stopTitle' : 'names.resumeTitle', { name: name.name_ar })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(stop ? 'names.stop' : 'names.resume')}
      dismissLabel={stop ? t('names.cancelStop') : undefined}
    >
      <Effect
        changes={t(stop ? 'names.stopChanges' : 'names.resumeChanges')}
        keeps={stop ? t('names.stopKeeps', { n: name.entry_count }) : t('names.resumeKeeps')}
      />
    </FormDialog>
  );
}
