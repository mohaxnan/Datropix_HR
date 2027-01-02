import { useEffect, useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { InviteRoles } from '@/modules/roles/users/UserDialogs';
import { MAX_INVITE_ROLES, invitableRoles } from '@/modules/roles/users/usersModel';
import { normalize } from '@/modules/settings/settingsSearch';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type BulkOutcome, invitationsApi, runBulk } from './invitationsApi';
import { BASIC_ROLE, type InvitationRights, type InvitationRow, canSend, unitsBelow } from './invitationsModel';
import { ServiceDown, useRowName } from './invitationUi';
import { useInviteRoles } from './useInviteRoles';

const GROUPS = ['DEPARTMENTS', 'LOCATIONS', 'EMPLOYEES', 'ALL'] as const;
type Group = (typeof GROUPS)[number];

interface Option {
  id: string;
  label: string;
  note?: string;
  disabled?: boolean;
}

/** A list to tick, with a search above it when it is long. What is ticked stays ticked while the search hides it. */
function CheckList({ label, options, chosen, error, onChange }: { label: string; options: readonly Option[]; chosen: ReadonlySet<string>; error?: string; onChange: (next: ReadonlySet<string>) => void }) {
  const { t } = usePeopleTranslation();
  const [q, setQ] = useState('');
  const words = normalize(q).split(' ').filter(Boolean);
  const shown = options.filter((option) => words.every((word) => normalize(`${option.label} ${option.note ?? ''}`).includes(word)));
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-sm font-medium">
        {label}
        <span aria-hidden="true" className="text-danger-fg">
          {' '}*
        </span>
      </legend>
      {options.length > 8 ? (
        <Field label={t('invitations.invite.search')}>{(control) => <Input {...control} type="search" value={q} onChange={(event) => setQ(event.target.value)} />}</Field>
      ) : null}
      <div className="max-h-60 overflow-y-auto rounded-input border border-border px-3 py-1">
        {shown.length === 0 ? <p className="py-2 text-sm text-muted-foreground">{t(options.length === 0 ? 'invitations.invite.nobody' : 'list.noResultsTitle')}</p> : null}
        {shown.map((option, index) => (
          <label key={option.id} className="flex min-h-(--control-height) items-center gap-2 py-1 text-sm">
            <input
              type="checkbox"
              className="size-4 shrink-0 accent-primary"
              checked={chosen.has(option.id)}
              disabled={option.disabled}
              aria-invalid={error && index === 0 ? true : undefined}
              onChange={(event) => {
                const next = new Set(chosen);
                if (event.target.checked) next.add(option.id);
                else next.delete(option.id);
                onChange(next);
              }}
            />
            <span className="min-w-0">
              {option.label}
              {option.note ? <span className="block text-xs text-muted-foreground">{option.note}</span> : null}
            </span>
          </label>
        ))}
      </div>
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
    </fieldset>
  );
}

const NOBODY: ReadonlySet<string> = new Set();

/**
 * Invites employees to sign in: some departments, some places, some people or everybody, with the roles they get. Who waits
 * or has accepted is not offered. `people` = the rows chosen on the page; without it the dialog asks whom.
 */
export function InviteDialog({
  people,
  rights,
  onClose,
  onDone,
}: {
  people: readonly InvitationRow[] | null;
  rights: InvitationRights;
  onClose: () => void;
  onDone: (outcome: BulkOutcome, rows: readonly InvitationRow[]) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const { can } = usePermissions();
  const client = useApiClient();
  const nameOf = useRowName();
  const lookups = usePeopleLookups();
  const { roles, mine } = useInviteRoles();
  const { state, reload } = useApiLoad(
    () => (people ? Promise.resolve({ data: { items: [...people], next: null, limited: false }, response: new Response() }) : invitationsApi.open(client)),
    [client, people],
  );
  const [group, setGroup] = useState<Group>('EMPLOYEES');
  const [chosen, setChosen] = useState(NOBODY);
  const [picked, setPicked] = useState<readonly string[] | null>(null);
  const [errors, setErrors] = useState<{ people?: string; roles?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const offered = roles ? invitableRoles(roles, mine) : [];
  // The employee's own role is ticked to begin with, when the caller may hand it out; he sees it and can take it away.
  const roleCodes = picked ?? offered.filter((role) => role.code === BASIC_ROLE).map((role) => role.code);

  /** Employees without a waiting or accepted invitation. */
  const rows = useMemo(
    () => (state.status === 'ready' ? state.data.items.filter((row) => row.subject === 'EMPLOYEE' && (row.state === 'NEVER_INVITED' || row.state === 'EXPIRED')) : []),
    [state],
  );
  const inGroup = useMemo(() => {
    if (people || group === 'ALL') return rows;
    if (group === 'EMPLOYEES') return rows.filter((row) => chosen.has(row.id));
    if (group === 'LOCATIONS') return rows.filter((row) => row.work_location_id && chosen.has(row.work_location_id));
    const units = unitsBelow(lookups.units, chosen);
    return rows.filter((row) => row.org_unit_id && units.has(row.org_unit_id));
  }, [people, group, rows, chosen, lookups.units]);
  const ready = inGroup.filter((row) => canSend(row, rights));
  const without = inGroup.length - ready.length;

  const options = useMemo((): Option[] => {
    const count = (n: number) => t('list.total', { count: n });
    if (group === 'EMPLOYEES')
      return rows.map((row) => ({
        id: row.id,
        label: nameOf(row),
        note: [row.employee_code, row.work_email ?? t('invitations.noEmail')].filter(Boolean).join(' · '),
        disabled: !row.work_email,
      }));
    if (group === 'LOCATIONS') {
      const places = new Map<string, { label: string; n: number }>();
      for (const row of rows) {
        if (!row.work_location_id) continue;
        const known = places.get(row.work_location_id);
        places.set(row.work_location_id, { label: pick(row.work_location_name_ar ?? '', row.work_location_name_en ?? ''), n: (known?.n ?? 0) + 1 });
      }
      return [...places].map(([id, { label, n }]) => ({ id, label, note: count(n) }));
    }
    return lookups.units.flatMap((unit) => {
      const below = unitsBelow(lookups.units, [unit.id]);
      const n = rows.filter((row) => row.org_unit_id && below.has(row.org_unit_id)).length;
      return n > 0 ? [{ id: unit.id, label: pick(unit.name_ar, unit.name_en), note: count(n) }] : [];
    });
  }, [group, rows, lookups.units, nameOf, pick, t]);

  useEffect(() => setErrors({}), [group, chosen, picked]);

  async function submit(): Promise<boolean> {
    if (state.status !== 'ready' || !roles) return false;
    const found = {
      ...(ready.length === 0 ? { people: t(inGroup.length > 0 ? 'invitations.invite.error.noEmail' : 'invitations.invite.error.people') } : {}),
      ...(roleCodes.length === 0 ? { roles: 'rolesRequired' } : roleCodes.length > MAX_INVITE_ROLES ? { roles: 'rolesTooMany' } : {}),
    };
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await runBulk(client, { kind: 'send', roleCodes: [...roleCodes].sort() }, ready.map((row) => row.id));
    setSaving(false);
    // Nothing was answered: the dialog stays, with what went wrong. Sending again leaves out who got one meanwhile.
    if (outcome.failure && outcome.results.length === 0) setFailure(outcome.failure);
    else onDone(outcome, ready);
    return false;
  }

  const down = failure?.code === 'SERVICE_UNAVAILABLE';
  return (
    <FormDialog
      title={t('invitations.invite.title')}
      description={t('invitations.invite.description')}
      saving={saving}
      failure={down ? null : failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={ready.length > 0 ? t('invitations.invite.submit', { n: ready.length }) : t('invitations.invite.submitNone')}
    >
      {down ? <ServiceDown /> : null}
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <>
          {people ? (
            <div className="flex flex-col gap-1 text-sm">
              <p className="font-medium">{t('invitations.invite.to')}</p>
              <p className="max-h-32 overflow-y-auto">{ready.map(nameOf).join(pick('، ', ', '))}</p>
            </div>
          ) : (
            <>
              <Field label={t('invitations.invite.to')} required>
                {(control) => (
                  <Select
                    {...control}
                    value={group}
                    onChange={(event) => {
                      setGroup(event.target.value as Group);
                      setChosen(NOBODY);
                    }}
                  >
                    {GROUPS.map((one) => (
                      <option key={one} value={one}>
                        {t(`invitations.invite.group.${one}`)}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
              {group === 'ALL' ? (
                errors.people ? <p className="text-xs font-medium text-danger-fg">{errors.people}</p> : null
              ) : (
                <CheckList key={group} label={t(`invitations.invite.group.${group}`)} options={options} chosen={chosen} error={errors.people} onChange={setChosen} />
              )}
            </>
          )}
          <p role="status" className="text-sm text-muted-foreground">
            {t('invitations.invite.count', { count: ready.length })}
          </p>
          {without > 0 ? (
            <InlineMessage tone="warning">
              {t('invitations.invite.without', { count: without })}{' '}
              {can(PERMISSION.employeeWrite) ? (
                <Link href={PEOPLE_PATHS.fileUpdate} className="font-medium underline underline-offset-4">
                  {t('invitations.invite.addMany')}
                </Link>
              ) : null}
            </InlineMessage>
          ) : null}
          <InviteRoles
            roles={roles}
            mine={mine}
            chosen={roleCodes}
            error={errors.roles}
            onToggle={(code, on) => setPicked(on ? [...roleCodes, code] : roleCodes.filter((one) => one !== code))}
          />
          <ul className="flex list-disc flex-col gap-1 ps-5 text-xs text-muted-foreground">
            <li>{t('invitations.invite.linkNote')}</li>
            <li>{t('invitations.invite.scopeNote')}</li>
          </ul>
        </>
      )}
    </FormDialog>
  );
}
