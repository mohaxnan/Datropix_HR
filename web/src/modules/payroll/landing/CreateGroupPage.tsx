import { CheckIcon, Trash2Icon, UserPlusIcon } from 'lucide-react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useGroupForm } from '../payGroups/groupForm';
import { cutoffReleased, payDaysAfter } from '../payGroups/cutoffModel';
import { ChoiceRow, SwitchRow } from '../payGroups/GroupSettingsCards';
import { type AttendanceSource, type GroupSettings, PAY_DAYS } from '../payGroups/groupSettingsModel';
import { GroupTeam } from '../payGroups/GroupTeam';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { Riyal, useGroupName, usePayGroups } from '../payGroups/PayGroupUi';
import { PeoplePicker } from '../payGroups/PeoplePicker';
import { type Person, type Placed, PlacingResults, usePlacing } from '../payGroups/placing';
import { usePaidInSar } from '../payGroups/usePaidInSar';
import { FactStrips } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS } from '../paths';
import { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type FirstChoices, saveFirstChoices, sourceOf } from './firstChoices';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

const FORM_ID = 'new-pay-group';

/** `/payroll/runs/new-group`: the group itself, its people, then who works on its runs. The group exists from the end of the first step. */
export function CreateGroupPage() {
  const { t } = usePayrollTranslation();
  const mayManage = usePermissions().can(PERMISSION.payrollRunManage);
  return mayManage ? <Steps /> : <DeniedState description={t('landing.create.denied')} />;
}

function Steps() {
  const entities = useLegalEntities();
  const { state, reload } = entities.load;
  // A group belongs to a legal entity: without their names there is nothing to choose from.
  return state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} /> : <StepsForm entities={entities} />;
}

function StepsForm({ entities }: { entities: ReturnType<typeof useLegalEntities> }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const mayChoose = can(PERMISSION.payrollComponentManage);
  const withTeam = can(PERMISSION.approvalsTypeManage) || can(PERMISSION.roleAssign);
  const [group, setGroup] = useState<PayGroup | null>(null);
  const [step, setStep] = useState<'info' | 'people' | 'team'>('info');
  const before = usePayGroups();
  const inSar = usePaidInSar();
  const company = useCompanySource(mayChoose ? before.groups[0]?.id : undefined);
  const [choices, setChoices] = useState<FirstChoices>({ cutoffDay: null, payDay: null, attendance: null });
  const [finishing, setFinishing] = useState(false);
  /** The group is there; what was chosen with it perhaps not. */
  const [choicesLost, setChoicesLost] = useState(false);
  const [tried, setTried] = useState(0);
  const formRef = useRef<HTMLFormElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const form = useGroupForm({
    entities: entities.list.map(({ id }) => ({ id, name: entities.name(id) })),
    defaultEntity: '',
    known: before.load.state.status === 'ready' ? before.groups : null,
    onSaved: (after) => void made(after),
  });

  async function made(after: PayGroup) {
    setFinishing(true);
    const wanted = { cutoff_day: choices.cutoffDay, pay_day: choices.payDay, attendance_source: sourceOf(choices.attendance, company) };
    if (wanted.cutoff_day !== null || wanted.pay_day !== null || wanted.attendance_source !== null) setChoicesLost(!(await saveFirstChoices(client, after.id, wanted)));
    setFinishing(false);
    setGroup(after);
    setStep('people');
  }
  const busy = form.saving || finishing;

  // A refused form takes the reader to what is missing; the next step starts at its heading.
  useEffect(() => {
    if (tried > 0) formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }, [tried]);
  useEffect(() => {
    if (step !== 'info') headingRef.current?.focus();
  }, [step]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!busy && (await form.submit())) setTried((before) => before + 1);
  }

  return (
    <>
      <PageHeader
        path={[{ label: t('runPage.path'), href: PAYROLL_PATHS.runs }, { label: t('landing.create.title') }]}
        title={t('landing.create.title')}
        actions={
          group ? (
            step === 'people' && withTeam ? (
              <Button type="button" className="max-md:h-11" onClick={() => setStep('team')}>
                {t('landing.create.next')}
              </Button>
            ) : (
              // A link, so that the last step can ask before something unsaved is left.
              <Button asChild className="max-md:h-11">
                <Link href={PAYROLL_PATHS.groupRuns(group.id)}>{t('landing.create.done')}</Link>
              </Button>
            )
          ) : (
            <>
              <Button type="submit" form={FORM_ID} className="max-md:h-11" aria-disabled={busy || undefined} aria-busy={busy || undefined}>
                {t('landing.create.next')}
              </Button>
              <Button asChild variant="outline" className="max-md:h-11">
                <Link href={PAYROLL_PATHS.runs}>{t('landing.create.back')}</Link>
              </Button>
            </>
          )
        }
      />
      <Stepper
        names={[t('landing.create.info'), t('landing.create.people'), ...(withTeam ? [t('landing.create.team')] : [])]}
        current={step === 'info' ? 0 : step === 'people' ? 1 : 2}
      />
      <div className={cn('mx-auto flex flex-col gap-4', step === 'team' ? 'max-w-160' : 'max-w-120')}>
        {group && choicesLost ? (
          <InlineMessage tone="warning" role="alert">
            {t('landing.create.choicesLost')}{' '}
            <Link href={PAYROLL_PATHS.payGroup(group.id, 'data')} className={cn('rounded-input underline underline-offset-4 hover:no-underline', focusRingClasses)}>
              {t('landing.create.choicesLink')}
            </Link>
            .
          </InlineMessage>
        ) : null}
        {group && step === 'team' ? (
          <>
            <StepHead title={t('landing.create.teamTitle')} text={t('landing.create.teamText')} headingRef={headingRef} />
            <GroupTeam groupId={group.id} />
          </>
        ) : group ? (
          <PeopleStep group={group} entity={entities.name(group.legal_entity_id)} headingRef={headingRef} />
        ) : (
          <form id={FORM_ID} ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
            <StepHead title={t('landing.create.infoTitle')} text={t('landing.create.infoText')} />
            {form.failure ? <SaveFailureMessage failure={form.failure} /> : null}
            {form.fields}
            {inSar ? <FactStrips facts={[{ label: t('paySettings.currency.name'), value: <Riyal /> }]} /> : null}
            {mayChoose ? <Choices value={choices} company={company} disabled={busy} onChange={setChoices} /> : null}
          </form>
        )}
      </div>
    </>
  );
}

const NOTHING: ClientResult<GroupSettings | null> = { data: null, response: new Response() };

/** What a group without a choice of its own takes from attendance, read from a group there is; null = not known. */
function useCompanySource(groupId: string | undefined): AttendanceSource | null {
  const client = useApiClient();
  const { state } = useApiLoad<GroupSettings | null>(() => (groupId ? payGroupsApi.settings(client, groupId) : Promise.resolve(NOTHING)), [client, groupId]);
  return state.status === 'ready' ? (state.data?.company_attendance_source ?? null) : null;
}

/** What the group may choose from the start; the rest is on the page of its settings. */
function Choices({ value, company, disabled, onChange }: { value: FirstChoices; company: AttendanceSource | null; disabled: boolean; onChange: (next: FirstChoices) => void }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} className="mt-3 flex flex-col gap-3 border-t border-border pt-5">
      <div>
        <h3 id={id} className="font-semibold">
          {t('landing.create.choices')}
        </h3>
        <p className="text-sm text-muted-foreground">{t('landing.create.choicesText')}</p>
      </div>
      {cutoffReleased() ? (
        <>
          <ChoiceRow
            label={t('paySettings.cutoff.name')}
            value={value.cutoffDay === null ? '' : String(value.cutoffDay)}
            disabled={disabled}
            onChange={(day) => {
              const cutoffDay = day ? Number(day) : null;
              onChange({ ...value, cutoffDay, payDay: value.payDay === cutoffDay ? null : value.payDay });
            }}
          >
            <option value="">{t('paySettings.cutoff.none')}</option>
            {PAY_DAYS.map((day) => (
              <option key={day} value={day}>
                {t('paySettings.payDay.monthly', { n: day })}
              </option>
            ))}
          </ChoiceRow>
          <p className="text-sm text-muted-foreground">{t('paySettings.cutoff.about')}</p>
        </>
      ) : null}
      <ChoiceRow label={t('paySettings.payDay.name')} value={value.payDay === null ? '' : String(value.payDay)} disabled={disabled} onChange={(day) => onChange({ ...value, payDay: day ? Number(day) : null })}>
        <option value="">{t('paySettings.payDay.none')}</option>
        {payDaysAfter(value.cutoffDay, value.payDay).map((day) => (
          <option key={day} value={day}>
            {t('paySettings.payDay.monthly', { n: day })}
          </option>
        ))}
      </ChoiceRow>
      <p className="text-sm text-muted-foreground">{t('paySettings.payDay.about')}</p>
      {company ? (
        <SwitchRow label={t('paySettings.sheet.include')} hint={t('paySettings.sheet.includeHint')} checked={value.attendance ?? company !== 'NONE'} disabled={disabled} onChange={(attendance) => onChange({ ...value, attendance })} />
      ) : null}
    </section>
  );
}

function Stepper({ names, current }: { names: readonly string[]; current: number }) {
  const { t } = usePayrollTranslation();
  return (
    <ol aria-label={t('landing.create.steps')} className="mt-9 mb-9 flex flex-wrap items-center justify-center gap-2.5 border-b border-border pb-4.5">
      {names.map((name, index) => (
        <li key={name} aria-current={index === current ? 'step' : undefined} className="flex items-center gap-2.5 text-sm">
          {index > 0 ? <span className="h-0.5 w-10 bg-border" aria-hidden="true" /> : null}
          <span className="flex items-center gap-2">
            <span className={cn('inline-flex size-6.5 items-center justify-center rounded-badge text-control', index <= current ? 'bg-primary text-primary-foreground' : 'bg-chip-neutral')} aria-hidden={index < current || undefined}>
              {index < current ? <CheckIcon className="size-3.5" /> : index + 1}
            </span>
            <span className={index === current ? 'font-semibold' : 'text-muted-foreground'}>{name}</span>
            {index < current ? <span className="sr-only">({t('landing.create.stepDone')})</span> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}

function StepHead({ title, text, headingRef }: { title: string; text: string; headingRef?: React.Ref<HTMLHeadingElement> }) {
  return (
    <div className="mb-2 text-center">
      <h2 ref={headingRef} tabIndex={headingRef ? -1 : undefined} className="text-xl font-semibold wrap-anywhere outline-none">{title}</h2>
      <p className="text-sm text-muted-foreground">{text}</p>
    </div>
  );
}

/** A move into the new group that was saved here. */
interface Stay {
  month: string;
  /** The group that paid him in that month. */
  before: string | undefined;
  /** From that month on another group pays him again. */
  until: Person['until'];
}
/** One person with every month he was added from, the earliest first: each is a move of its own (q1152-5). */
interface Added {
  person: Person;
  stays: readonly Stay[];
}

function withStay(list: readonly Added[], { person, month }: Placed): readonly Added[] {
  const old = list.find((one) => one.person.id === person.id)?.stays ?? [];
  const mine = (until: Person['until']) => old.some((stay) => stay.month === until?.month);
  const stays = [...old.filter((stay) => stay.month !== month), { month, before: person.expected, until: mine(person.until) ? undefined : person.until }].sort((a, b) => a.month.localeCompare(b.month));
  // Who is added again from the month he was sent back in goes on without a break.
  const joined = stays.map((stay) => (stay.month < month && stay.until && stay.until.month === month ? { ...stay, until: undefined } : stay));
  return [...list.filter((one) => one.person.id !== person.id), { person, stays: joined }];
}

/** The people of the new group, some at a time, each time from the month chosen for them; who was added by mistake is taken out again. */
function PeopleStep({ group, entity, headingRef }: { group: PayGroup; entity: string; headingRef: React.Ref<HTMLHeadingElement> }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  // To say which group pays each of them now.
  const { groups } = usePayGroups(group.legal_entity_id);
  const [added, setAdded] = useState<readonly Added[]>([]);
  /** What was done last, and about whom it is not known. */
  const [said, setSaid] = useState('');
  const [placing, setPlacing] = useState(false);
  const saidRef = useRef<HTMLDivElement>(null);
  return (
    <div className="flex flex-col gap-4">
      <StepHead title={t('landing.create.peopleTitle', { group: groupName(group) })} text={t('landing.create.peopleText')} headingRef={headingRef} />
      <div ref={saidRef} role="status" tabIndex={-1} className="text-sm whitespace-pre-line outline-none empty:hidden">
        {said}
      </div>
      {added.length === 0 ? (
        <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('landing.create.nobody')}</p>
      ) : (
        <ul aria-label={t('landing.create.added')} className="divide-y divide-border rounded-card border border-border text-sm">
          {added.map((one) => (
            <AddedPerson
              key={one.person.id}
              one={one}
              group={group}
              groups={groups}
              onStays={(stays) => setAdded((now) => now.map((who) => (who.person.id === one.person.id ? { ...who, stays } : who)))}
              onRemoved={(message) => {
                setAdded((now) => now.filter(({ person }) => person.id !== one.person.id));
                setSaid(message);
                // His row, and the button in it, are gone.
                saidRef.current?.focus();
              }}
            />
          ))}
        </ul>
      )}
      <Button type="button" variant="outline" className="self-center max-md:h-11" aria-haspopup="dialog" onClick={() => setPlacing(true)}>
        <UserPlusIcon aria-hidden="true" />
        {t('landing.create.add')}
      </Button>
      {placing ? (
        <PeoplePicker
          group={group}
          groups={groups}
          entity={entity}
          onClose={() => setPlacing(false)}
          onPlaced={(message, _complete, moved) => {
            setPlacing(false);
            setSaid(message);
            setAdded((now) => moved.reduce(withStay, now));
          }}
        />
      ) : null}
    </div>
  );
}

/**
 * Taken out, he is paid again by the group that paid him before, in every month he was added from. The latest goes first: a move only
 * holds until the next saved one. Where one is refused the others stay, and so does he in the list, with what is still stored.
 */
function AddedPerson({ one: { person, stays }, group, groups, onStays, onRemoved }: { one: Added; group: PayGroup; groups: readonly PayGroup[]; onStays: (stays: readonly Stay[]) => void; onRemoved: (message: string) => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const groupName = useGroupName();
  const back = usePlacing(group);
  const [removing, setRemoving] = useState(false);
  const homeOf = ({ before }: Stay) => groups.find(({ id }) => id === before);
  // One whose group is not known could only be taken out by halves.
  const known = stays.every(homeOf);

  async function remove() {
    if (removing) return;
    setRemoving(true);
    let left = stays;
    let said: Array<{ to: string; message: string }> = [];
    for (;;) {
      const last = left.at(-1);
      const home = last && homeOf(last);
      if (!home) break;
      const { rest, summary } = await back.place([{ ...person, expected: group.id, until: last.until }], last.month, home);
      if (rest.length > 0) break;
      // From an earlier month on into the same group: that says the later one too.
      if (summary) said = [{ to: home.id, message: summary.message }, ...(said[0]?.to === home.id ? said.slice(1) : said)];
      left = left.slice(0, -1).map((stay, index, all) => (index === all.length - 1 && !stay.until ? { ...stay, until: { group: groupName(home), month: last.month } } : stay));
      onStays(left);
    }
    setRemoving(false);
    if (left.length === 0) onRemoved(said.map(({ message }) => message).join('\n'));
  }

  return (
    <li className="flex flex-col gap-2 px-4 py-2.5">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0 wrap-anywhere">
          <bdi className="font-semibold">{person.label}</bdi>
          {/* A later month goes on from the one before it, unless another group pays him in between. */}
          {stays.map(({ month, until }, index) =>
            index > 0 && !stays[index - 1]!.until && !until ? null : (
              <span key={month} className="block text-muted-foreground">
                {t('landing.create.from', { month: monthLabel(month) })}
                {until ? ` ${t('landing.create.until', { last: monthLabel(shiftMonth(until.month, -1)), group: until.group })}` : null}
              </span>
            ),
          )}
        </div>
        {known ? (
          <Button type="button" size="icon" variant="ghost" className="shrink-0 max-md:size-11" aria-label={t('landing.create.remove', { name: person.label })} title={t('landing.create.remove', { name: person.label })} aria-disabled={removing || undefined} aria-busy={removing || undefined} onClick={() => void remove()}>
            <Trash2Icon aria-hidden="true" />
          </Button>
        ) : null}
      </div>
      {back.failure ? <SaveFailureMessage failure={back.failure} /> : null}
      <PlacingResults results={back.results.filter(({ result }) => result !== 'moved')} groupOff={back.groupOff} />
    </li>
  );
}
