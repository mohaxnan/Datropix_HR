import { EllipsisVerticalIcon, InfoIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { Popover } from 'radix-ui';
import { type KeyboardEvent, type PointerEvent, type ReactNode, type Ref, useEffect, useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Select, focusRingClasses } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ControlLookProvider } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';
import { SettingsCard } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type Members, PersonAvatar, PersonSelect, useMembers, usePersonName } from './PersonSelect';
import { RolesDialog, useRoleName } from './RolesDialog';
import { LeaveQuestion, SaveLine } from './SaveLine';
import { payGroupsApi } from './payGroupsApi';
import {
  type ApprovalDraft,
  type GroupRole,
  MAX_APPROVERS,
  MAX_MANAGERS,
  type ManagerRow,
  type ManagersDraft,
  type Person,
  type RowProblems,
  type Team,
  type TeamRow,
  approvalOf,
  approvalProblems,
  managerProblems,
  managersOf,
  moved,
  refusedRows,
  reviewerOf,
  sameApproval,
  sameManagers,
  sameReviewer,
} from './teamModel';
import { useRowOrder } from './useRowOrder';
import { type Editing, type SavedPart, useSavedPart } from './useSavedPart';

const APPROVAL: SavedPart<Team, ApprovalDraft> = {
  read: approvalOf,
  same: sameApproval,
  load: (client, now) => payGroupsApi.team(client, now.pay_group_id),
  send: (client, now, { on, rows }) =>
    payGroupsApi.setApproval(client, now.pay_group_id, { approval_required: on, approver_membership_ids: rows.map(({ id }) => id), expected_version: now.version }),
};
const MANAGERS: SavedPart<Team, ManagersDraft> = {
  read: managersOf,
  same: sameManagers,
  load: (client, now) => payGroupsApi.team(client, now.pay_group_id),
  send: (client, now, rows) =>
    payGroupsApi.setManagers(client, now.pay_group_id, { managers: rows.flatMap(({ id, role }) => (role ? [{ membership_id: id, role }] : [])), expected_version: now.version }),
};

const REVIEWER: SavedPart<Team, Person | null> = {
  read: reviewerOf,
  same: sameReviewer,
  load: (client, now) => payGroupsApi.team(client, now.pay_group_id),
  send: (client, now, person) => payGroupsApi.setReviewer(client, now.pay_group_id, { membership_id: person?.id || null, expected_version: now.version }),
};

/** The third part: who approves the runs of the group, one after the other, and who works on them with which role (T-0250 S3). */
export function GroupTeam({ groupId }: { groupId: string }) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payGroupsApi.team(client, groupId), [client, groupId]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const team = state.data;
  const mayChange = team.may_change_approval || team.may_change_attendance_reviewer === true || team.roles.some(({ may_assign: may }) => may);
  return mayChange ? <EditTeam team={team} onTeam={setData} /> : <ReadTeam team={team} />;
}

function EditTeam({ team, onTeam }: { team: Team; onTeam: (team: Team) => void }) {
  const { t } = usePayrollTranslation();
  const members = useMembers(team.pay_group_id);
  const approval = useSavedPart(APPROVAL, team, onTeam);
  const managers = useSavedPart(MANAGERS, team, onTeam);
  const reviewer = useSavedPart(REVIEWER, team, onTeam);
  const guard = useLeaveGuard(approval.dirty || managers.dirty || reviewer.dirty, PAYROLL_PATHS.payGroups);
  return (
    <div className="flex flex-col gap-7">
      {members.state.status === 'failed' ? (
        <InlineMessage tone={members.state.failure.kind === 'denied' ? 'info' : 'warning'}>
          <p>{t(members.state.failure.kind === 'denied' ? 'paySettings.team.listDenied' : 'paySettings.team.listFailed')}</p>
          {members.state.failure.kind === 'denied' ? null : (
            <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={members.reload}>
              {t('landing.retry')}
            </Button>
          )}
        </InlineMessage>
      ) : null}
      {team.may_change_approval ? <EditApproval editing={approval} members={members} /> : <ReadApproval team={team} />}
      {team.roles.some(({ may_assign: may }) => may) ? <EditManagers team={team} editing={managers} members={members} /> : <ReadManagers team={team} />}
      {team.may_change_attendance_reviewer ? <EditReviewer editing={reviewer} members={members} /> : <ReadReviewer team={team} />}
      <LeaveQuestion guard={guard} />
    </div>
  );
}

const NO_PROBLEMS: RowProblems = new Map();
let created = 0;
/** A key no saved row has. */
const newRow = (): TeamRow => ({ key: `new-${(created += 1)}`, id: '', employee: null, active: true, canDecide: true });

const listClasses = 'overflow-hidden rounded-card border border-border';
const rowClasses = 'flex items-start gap-1.5 border-b border-border px-3.5 py-2.5 last:border-b-0 sm:gap-2.5';

function Place({ index }: { index: number }) {
  return (
    <span className="mt-2 inline-flex size-7 shrink-0 items-center justify-center rounded-badge border border-input bg-border text-control tabular-nums" aria-hidden="true">
      {index + 1}
    </span>
  );
}

function RowError({ id, problem }: { id: string; problem: string | undefined }) {
  const { t } = usePayrollTranslation();
  return problem ? (
    <p id={id} className="mt-1 text-xs font-medium text-danger-fg">
      {t(`paySettings.team.err.${problem}`)}
    </p>
  ) : null;
}

/** Beside a name that is not to be chosen here. */
function PersonLine({ person, children }: { person: Person; children?: ReactNode }) {
  const nameOf = usePersonName();
  const name = nameOf(person);
  return (
    <span className="flex min-h-11 min-w-0 grow items-center gap-2.5">
      <PersonAvatar name={person.employee ? name : null} />
      <span className="min-w-0 wrap-anywhere">
        <span className="block">{name}</span>
        {children}
      </span>
    </span>
  );
}

function NoAccess({ what }: { what: 'approver' | 'manager' | 'decide' | 'reviewer' }) {
  const { t } = usePayrollTranslation();
  return <span className="block text-xs text-warning-fg">{t(`paySettings.team.noAccess.${what}`)}</span>;
}

/** Who is in the chain and could not decide now, and what becomes of his step then. */
function ApproverNote({ row }: { row: Person }) {
  if (!row.active) return <NoAccess what="approver" />;
  return row.canDecide ? null : <NoAccess what="decide" />;
}

/** While the switch is on: they decide one after the other, and who does when the only one of them sent the run (q988-3). */
function OwnPath() {
  const { t } = usePayrollTranslation();
  return (
    <p className="text-sm text-muted-foreground">
      {t('paySettings.team.onEffect')} {t('paySettings.team.ownRun')}
    </p>
  );
}

/** While the switch is off: the company's own path decides, never nobody. Its page is linked for whoever may open it. */
function CompanyPath() {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  return (
    <p className="text-sm text-muted-foreground">
      {t('paySettings.team.company')} {can(PERMISSION.approvalsUse) || can(PERMISSION.approvalsTypeManage) ? <CompanyPathLink /> : null}
    </p>
  );
}

function CompanyPathLink() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const type = state.status === 'ready' ? state.data.items.find(({ code }) => code === 'payroll_run') : undefined;
  return type ? (
    <Link href={APPROVALS_PATHS.type(type.id, 'paths')} className={cn('rounded-input text-foreground underline underline-offset-4 hover:no-underline', focusRingClasses)}>
      {t('paySettings.roles.link')}
    </Link>
  ) : null;
}

function EditApproval({ editing, members }: { editing: Editing<ApprovalDraft>; members: Members }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const switchId = useId();
  const { value, saved, saving, change } = editing;
  const [tried, setTried] = useState(false);
  const [openRow, setOpenRow] = useState<string | null>(null);
  const [said, setSaid] = useState('');
  const handles = useRef(new Map<string, HTMLButtonElement>());
  const [focusOn, setFocusOn] = useState<string | null>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const problems = approvalProblems(value, saved);
  const refused = editing.note?.kind === 'refused' ? refusedRows(editing.note.failure, 'approver_membership_ids', value.rows) : NO_PROBLEMS;
  const mayPick = members.state.status !== 'failed' || members.state.failure.kind !== 'denied';
  const labelOf = (row: TeamRow, index: number) => (row.id ? nameOf(row) : t('paySettings.team.approver', { n: index + 1 }));

  // A row that moved is another place in the page: the keyboard goes with it.
  useEffect(() => {
    if (!focusOn) return;
    handles.current.get(focusOn)?.focus();
    setFocusOn(null);
  }, [focusOn]);

  const setRows = (rows: readonly TeamRow[]) => change({ ...value, rows });
  function move(from: number, to: number) {
    if (saving || to < 0 || to >= value.rows.length || to === from) return;
    const row = value.rows[from]!;
    setRows(moved(value.rows, from, to));
    setSaid(t('paySettings.team.moved', { name: labelOf(row, from), n: to + 1, of: value.rows.length }));
    setFocusOn(row.key);
  }
  const order = useRowOrder(move);

  function add() {
    const row = newRow();
    setTried(false);
    setOpenRow(row.key);
    setRows([...value.rows, row]);
  }
  function save() {
    setTried(true);
    if (!problems.empty && problems.rows.size === 0) void editing.save().then(() => setTried(false));
  }

  return (
    <SettingsCard id="pay-group-approval" title={t('paySettings.team.approval')}>
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <label htmlFor={switchId} className="block text-sm font-semibold">
            {t('paySettings.team.required')}
          </label>
          <p id={`${switchId}-hint`} className="text-sm text-muted-foreground">
            {t('paySettings.team.requiredHint')}
          </p>
        </div>
        <Switch id={switchId} aria-describedby={`${switchId}-hint`} checked={value.on} disabled={saving} onCheckedChange={(on) => change({ ...value, on })} />
      </div>
      {value.on ? <OwnPath /> : <CompanyPath />}
      <div className={listClasses}>
        <ul ref={order.list} aria-label={t('paySettings.team.approvers')} className="empty:hidden">
          {value.rows.map((row, index) => {
            const problem = refused.get(row.key) ?? (tried ? problems.rows.get(row.key) : undefined);
            const errorId = `${switchId}-${row.key}`;
            const line = order.lineAt(index);
            return (
              <li
                key={row.key}
                className={cn(
                  rowClasses,
                  'relative',
                  order.pulling === index ? 'bg-accent opacity-60' : undefined,
                )}
              >
                {line ? <span aria-hidden="true" className={cn('absolute inset-x-0 h-0.5 bg-foreground', line === 'before' ? 'top-0' : 'bottom-0')} /> : null}
                <Place index={index} />
                <OrderHandle
                  name={labelOf(row, index)}
                  index={index}
                  count={value.rows.length}
                  disabled={saving}
                  buttonRef={(node) => {
                    if (node) handles.current.set(row.key, node);
                    else handles.current.delete(row.key);
                  }}
                  onPull={(event) => order.start(event, index)}
                  wasPulled={order.wasPulled}
                  onMove={(to) => move(index, to)}
                />
                <div className="min-w-0 grow">
                  {mayPick ? (
                    <PersonSelect
                      value={row}
                      label={t('paySettings.team.approver', { n: index + 1 })}
                      members={members}
                      taken={new Set(value.rows.map(({ id }) => id))}
                      decides
                      disabled={saving}
                      error={problem !== undefined}
                      errorId={errorId}
                      startOpen={openRow === row.key}
                      onChange={(person) => setRows(value.rows.map((one) => (one.key === row.key ? { ...person, key: row.key } : one)))}
                    />
                  ) : (
                    <PersonLine person={row} />
                  )}
                  {problem ? null : <ApproverNote row={row} />}
                  <RowError id={errorId} problem={problem} />
                </div>
                <RemoveButton
                  name={labelOf(row, index)}
                  disabled={saving}
                  onRemove={() => {
                    setRows(value.rows.filter(({ key }) => key !== row.key));
                    requestAnimationFrame(() => addRef.current?.focus());
                  }}
                />
              </li>
            );
          })}
        </ul>
        {mayPick ? (
          <AddRow buttonRef={addRef} first={value.rows.length === 0} label={t('paySettings.team.addApprover')} full={value.rows.length >= MAX_APPROVERS ? t('paySettings.team.fullApprovers', { n: MAX_APPROVERS }) : null} disabled={saving} onAdd={add} />
        ) : value.rows.length === 0 ? (
          <p className="px-3.5 py-3 text-sm text-muted-foreground">{t('paySettings.team.noApprovers')}</p>
        ) : null}
      </div>
      <p role="status" className="sr-only">
        {said}
      </p>
      {tried && problems.empty ? (
        <InlineMessage tone="danger" role="alert">
          {t('paySettings.team.err.empty')}
        </InlineMessage>
      ) : null}
      <SaveLine editing={editing} refused={refused.size > 0 ? t('paySettings.team.rowsRefused') : undefined} onSave={save} onDiscard={() => setTried(false)} now={<ApprovalWords draft={saved} />} />
    </SettingsCard>
  );
}

/** Pulls the row to another place; the arrow keys move it by one, and a press offers the same two steps. */
function OrderHandle({
  name,
  index,
  count,
  disabled,
  buttonRef,
  onPull,
  wasPulled,
  onMove,
}: {
  name: string;
  index: number;
  count: number;
  disabled: boolean;
  buttonRef: (node: HTMLButtonElement | null) => void;
  onPull: (event: PointerEvent) => void;
  wasPulled: () => boolean;
  onMove: (to: number) => void;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  function onKeyDown(event: KeyboardEvent) {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    onMove(index + (event.key === 'ArrowDown' ? 1 : -1));
  }
  const step = (to: number) => {
    setOpen(false);
    onMove(to);
  };
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
          ref={buttonRef}
          type="button"
          disabled={disabled}
          aria-label={t('paySettings.team.order', { name, n: index + 1, of: count })}
          className={cn('flex h-11 w-7 shrink-0 cursor-grab touch-none items-center justify-center rounded-input text-muted-foreground hover:text-foreground active:cursor-grabbing', focusRingClasses)}
          onPointerDown={onPull}
          // The press that ends a pull opens nothing; the keyboard's press has no `detail`.
          onClick={(event) => (event.detail > 0 && wasPulled() ? event.preventDefault() : undefined)}
          onKeyDown={onKeyDown}
        >
          <EllipsisVerticalIcon className="size-5" aria-hidden="true" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-theme-scope="payroll"
          align="start"
          sideOffset={2}
          collisionPadding={12}
          aria-label={t('paySettings.team.order', { name, n: index + 1, of: count })}
          className="z-40 flex flex-col gap-1 rounded-card border border-border bg-popover p-1.5 text-popover-foreground shadow-lg outline-none"
        >
          <Button type="button" variant="ghost" className="justify-start max-md:h-11" disabled={index === 0} onClick={() => step(index - 1)}>
            {t('paySettings.team.up')}
          </Button>
          <Button type="button" variant="ghost" className="justify-start max-md:h-11" disabled={index === count - 1} onClick={() => step(index + 1)}>
            {t('paySettings.team.down')}
          </Button>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function RemoveButton({ name, disabled, quiet = false, onRemove }: { name: string; disabled: boolean; quiet?: boolean; onRemove: () => void }) {
  const { t } = usePayrollTranslation();
  return (
    <button
      type="button"
      disabled={disabled}
      aria-label={t('paySettings.team.remove', { name })}
      className={cn('flex size-11 shrink-0 items-center justify-center rounded-input hover:text-danger-fg disabled:opacity-60', quiet ? 'text-muted-foreground' : undefined, focusRingClasses)}
      onClick={onRemove}
    >
      <Trash2Icon className="size-5" aria-hidden="true" />
    </button>
  );
}

function AddRow({ buttonRef, first, label, full, disabled, onAdd }: { buttonRef: Ref<HTMLButtonElement>; /** The list is empty. */ first: boolean; label: string; full: string | null; disabled: boolean; onAdd: () => void }) {
  return (
    <div className={cn('px-3.5 py-2.5', first ? undefined : 'border-t border-border')}>
      {full ? (
        <p className="text-sm text-muted-foreground">{full}</p>
      ) : (
        <Button ref={buttonRef} type="button" variant="outline" className="max-md:h-11" disabled={disabled} onClick={onAdd}>
          <PlusIcon aria-hidden="true" />
          {label}
        </Button>
      )}
    </div>
  );
}

function ApprovalWords({ draft }: { draft: ApprovalDraft }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  return (
    <>
      <p>{t(draft.on ? 'paySettings.team.nowOn' : 'paySettings.team.nowOff')}</p>
      <ol className="list-decimal ps-5">
        {draft.rows.map((row) => (
          <li key={row.key}>{nameOf(row)}</li>
        ))}
      </ol>
    </>
  );
}

function ManagersWords({ rows }: { rows: ManagersDraft }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const roleName = useRoleName();
  if (rows.length === 0) return <p>{t('paySettings.team.noManagers')}</p>;
  return (
    <ul className="list-disc ps-5">
      {rows.map((row) => (
        <li key={row.key}>
          {nameOf(row)}: {row.role ? roleName(row.role) : null}
        </li>
      ))}
    </ul>
  );
}

function AboutRoles({ team }: { team: Team }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" variant="link" className="px-0 text-foreground underline max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        {t('paySettings.team.aboutRoles')}
        <InfoIcon aria-hidden="true" />
      </Button>
      {open ? <RolesDialog roles={team.roles} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

function EditManagers({ team, editing, members }: { team: Team; editing: Editing<ManagersDraft>; members: Members }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const roleName = useRoleName();
  const baseId = useId();
  const { value, saved, saving, change } = editing;
  const [tried, setTried] = useState(false);
  const [openRow, setOpenRow] = useState<string | null>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const problems = managerProblems(value, saved);
  const refused = editing.note?.kind === 'refused' ? refusedRows(editing.note.failure, 'managers', value) : NO_PROBLEMS;
  const mayPick = members.state.status !== 'failed' || members.state.failure.kind !== 'denied';
  const mine = team.roles.filter(({ may_assign: may }) => may).map(({ role }) => role);
  const labelOf = (row: TeamRow, index: number) => (row.id ? nameOf(row) : t('paySettings.team.manager', { n: index + 1 }));
  const setRow = (key: string, next: Partial<ManagerRow>) => change(value.map((one) => (one.key === key ? { ...one, ...next } : one)));

  function add() {
    const row: ManagerRow = { ...newRow(), role: '' };
    setTried(false);
    setOpenRow(row.key);
    change([...value, row]);
  }
  function save() {
    setTried(true);
    if (problems.size === 0) void editing.save().then(() => setTried(false));
  }

  return (
    <SettingsCard id="pay-group-managers" title={t('paySettings.team.managers')} about={t('paySettings.team.managersAbout')} action={<AboutRoles team={team} />}>
      {mine.length < team.roles.length ? <p className="text-sm text-muted-foreground">{t('paySettings.team.someRoles')}</p> : null}
      <div className={listClasses}>
        <ul aria-label={t('paySettings.team.managers')} className="empty:hidden">
          {value.map((row, index) => {
            const problem = refused.get(row.key) ?? (tried ? problems.get(row.key) : undefined);
            const errorId = `${baseId}-${row.key}`;
            // A role this reader may not give may not be taken by him either.
            const was = saved.find(({ key }) => key === row.key)?.role;
            if (was && !mine.includes(was)) return <ManagerLine key={row.key} row={row} />;
            return (
              <li key={row.key} className={rowClasses}>
                <div className="min-w-0 grow">
                  <div className="grid gap-2 sm:grid-cols-11">
                    <div className="min-w-0 sm:col-span-6">
                      {mayPick ? (
                        <PersonSelect
                          value={row}
                          label={t('paySettings.team.manager', { n: index + 1 })}
                          members={members}
                          taken={new Set(value.map(({ id }) => id))}
                          disabled={saving}
                          error={problem !== undefined && problem !== 'role'}
                          errorId={errorId}
                          startOpen={openRow === row.key}
                          onChange={(person) => setRow(row.key, person)}
                        />
                      ) : (
                        <PersonLine person={row} />
                      )}
                    </div>
                    <div className="min-w-0 sm:col-span-5">
                      {/* Also where a group is created, outside the settings. */}
                      <ControlLookProvider value="settings">
                        <Select
                          className="h-11 truncate"
                          aria-label={t('paySettings.team.roleOf', { name: labelOf(row, index) })}
                          aria-invalid={problem === 'role' || undefined}
                          aria-describedby={problem === 'role' ? errorId : undefined}
                          disabled={saving}
                          value={row.role}
                          onChange={(event) => setRow(row.key, { role: event.target.value as GroupRole })}
                        >
                          {row.role ? null : <option value="">{t('paySettings.team.chooseRole')}</option>}
                          {mine.map((role) => (
                            <option key={role} value={role}>
                              {roleName(role)}
                            </option>
                          ))}
                        </Select>
                      </ControlLookProvider>
                    </div>
                  </div>
                  {row.active || problem ? null : <NoAccess what="manager" />}
                  <RowError id={errorId} problem={problem} />
                </div>
                <RemoveButton
                  quiet
                  name={labelOf(row, index)}
                  disabled={saving}
                  onRemove={() => {
                    change(value.filter(({ key }) => key !== row.key));
                    requestAnimationFrame(() => addRef.current?.focus());
                  }}
                />
              </li>
            );
          })}
        </ul>
        {mayPick ? (
          <AddRow buttonRef={addRef} first={value.length === 0} label={t('paySettings.team.addManager')} full={value.length >= MAX_MANAGERS ? t('paySettings.team.fullManagers', { n: MAX_MANAGERS }) : null} disabled={saving} onAdd={add} />
        ) : value.length === 0 ? (
          <p className="px-3.5 py-3 text-sm text-muted-foreground">{t('paySettings.team.noManagers')}</p>
        ) : null}
      </div>
      <SaveLine editing={editing} refused={refused.size > 0 ? t('paySettings.team.rowsRefused') : undefined} onSave={save} onDiscard={() => setTried(false)} now={<ManagersWords rows={saved} />} />
    </SettingsCard>
  );
}

/** One person, or nobody: he confirms the attendance sheets of this group beside whoever has the right (T-0288). */
function EditReviewer({ editing, members }: { editing: Editing<Person | null>; members: Members }) {
  const { t } = usePayrollTranslation();
  const nameOf = usePersonName();
  const errorId = useId();
  const { value, saved, saving, change } = editing;
  const [asked, setAsked] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  const mayPick = members.state.status !== 'failed' || members.state.failure.kind !== 'denied';
  const refused = editing.note?.kind === 'refused' && editing.note.failure.details.some(({ field, code }) => field === 'membership_id' && code === 'NOT_FOUND');
  return (
    <SettingsCard id="pay-group-reviewer" title={t('paySettings.team.reviewer.title')} about={t('paySettings.team.reviewer.about')}>
      <div className={listClasses}>
        {value ? (
          <div className={rowClasses}>
            <div className="min-w-0 grow">
              {mayPick ? (
                <PersonSelect
                  value={value}
                  label={t('paySettings.team.reviewer.title')}
                  members={members}
                  taken={new Set([value.id])}
                  disabled={saving}
                  error={refused}
                  errorId={errorId}
                  startOpen={asked && !value.id}
                  onChange={change}
                />
              ) : (
                <PersonLine person={value} />
              )}
              {value.active || refused ? null : <NoAccess what="reviewer" />}
              <RowError id={errorId} problem={refused ? 'gone' : undefined} />
            </div>
            <RemoveButton
              quiet
              name={value.id ? nameOf(value) : t('paySettings.team.reviewer.title')}
              disabled={saving}
              onRemove={() => {
                change(null);
                requestAnimationFrame(() => addRef.current?.focus());
              }}
            />
          </div>
        ) : mayPick ? (
          <AddRow
            buttonRef={addRef}
            first
            label={t('paySettings.team.reviewer.choose')}
            full={null}
            disabled={saving}
            onAdd={() => {
              setAsked(true);
              change({ id: '', employee: null, active: true, canDecide: true });
            }}
          />
        ) : (
          <p className="px-3.5 py-3 text-sm text-muted-foreground">{t('paySettings.team.reviewer.none')}</p>
        )}
      </div>
      <SaveLine editing={editing} refused={refused ? t('paySettings.team.rowsRefused') : undefined} onSave={() => void editing.save()} onDiscard={() => setAsked(false)} now={<p>{saved ? nameOf(saved) : t('paySettings.team.reviewer.none')}</p>} />
    </SettingsCard>
  );
}

/** Nothing where the server does not know of one. */
function ReadReviewer({ team }: { team: Team }) {
  const { t } = usePayrollTranslation();
  if (team.attendance_reviewer === undefined) return null;
  const person = reviewerOf(team);
  return (
    <SettingsCard id="pay-group-reviewer" title={t('paySettings.team.reviewer.title')} about={t('paySettings.team.reviewer.about')}>
      {person ? (
        <div className={listClasses}>
          <div className={rowClasses}>
            <PersonLine person={person}>{person.active ? null : <NoAccess what="reviewer" />}</PersonLine>
          </div>
        </div>
      ) : (
        <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('paySettings.team.reviewer.none')}</p>
      )}
    </SettingsCard>
  );
}

function ManagerLine({ row }: { row: ManagerRow }) {
  const roleName = useRoleName();
  return (
    <li className={rowClasses}>
      <PersonLine person={row}>
        <span className="block text-sm text-muted-foreground">{row.role ? roleName(row.role) : null}</span>
        {row.active ? null : <NoAccess what="manager" />}
      </PersonLine>
    </li>
  );
}

function ReadTeam({ team }: { team: Team }) {
  return (
    <div className="flex flex-col gap-7">
      <ReadApproval team={team} />
      <ReadManagers team={team} />
      <ReadReviewer team={team} />
    </div>
  );
}

function ReadApproval({ team }: { team: Team }) {
  const { t } = usePayrollTranslation();
  const { on, rows } = approvalOf(team);
  return (
    <SettingsCard id="pay-group-approval" title={t('paySettings.team.approval')}>
      <p className="text-sm font-semibold">{t(on ? 'paySettings.team.nowOn' : 'paySettings.team.nowOff')}</p>
      {on ? <OwnPath /> : <CompanyPath />}
      {rows.length > 0 ? (
        <ol aria-label={t('paySettings.team.approvers')} className={listClasses}>
          {rows.map((row, index) => (
            <li key={row.key} className={rowClasses}>
              <Place index={index} />
              <PersonLine person={row}><ApproverNote row={row} /></PersonLine>
            </li>
          ))}
        </ol>
      ) : null}
    </SettingsCard>
  );
}

function ReadManagers({ team }: { team: Team }) {
  const { t } = usePayrollTranslation();
  const rows = managersOf(team);
  return (
    <SettingsCard id="pay-group-managers" title={t('paySettings.team.managers')} about={t('paySettings.team.managersAbout')} action={<AboutRoles team={team} />}>
      {rows.length === 0 ? (
        <p className="rounded-card border border-border px-4 py-6 text-center text-sm text-muted-foreground">{t('paySettings.team.noManagers')}</p>
      ) : (
        <ul aria-label={t('paySettings.team.managers')} className={listClasses}>
          {rows.map((row) => (
            <ManagerLine key={row.key} row={row} />
          ))}
        </ul>
      )}
    </SettingsCard>
  );
}
