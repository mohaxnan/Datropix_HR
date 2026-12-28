import { CircleCheckIcon, CircleMinusIcon, PencilIcon, PlusIcon, StarIcon, UserPlusIcon, UsersIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog, TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { tdClasses, thClasses, useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { PlaceMemberDialog } from './PlaceMemberDialog';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, cleanName, groupNameProblem, groupsOf, nameTaken, turnOffRefusal } from './payGroupsModel';
import { useGroupName, usePayGroups } from './PayGroupUi';

type Task = { what: 'create'; entity: string } | { what: 'rename' | 'switch' | 'place'; group: PayGroup };

/**
 * `/payroll/pay-groups` — the pay groups of each legal entity (T-0250 S1): the default group and the company's own.
 * With `payroll.run.manage`: a new group, another name, on / off, and placing an employee in a group from a month.
 * Readers (`payroll.run.read`) see the list only.
 */
export function PayGroupsPage() {
  const { t } = usePayrollTranslation();
  const permissions = usePermissions();
  const mayManage = permissions.can(PERMISSION.payrollRunManage);
  // Placing somebody means choosing him from the employee list.
  const mayPlace = mayManage && permissions.can(PERMISSION.employeeRead);
  const entities = useLegalEntities();
  const { load, groups } = usePayGroups();
  const groupName = useGroupName();
  const [task, setTask] = useState<Task | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);

  // What was done is said where a screen reader hears it, and the keyboard goes on from there.
  useEffect(() => {
    if (done) doneRef.current?.focus();
  }, [done]);

  function open(next: Task) {
    setDone(null);
    setTask(next);
  }

  function finished(message: string, after?: PayGroup) {
    if (after) {
      const known = groups.some((group) => group.id === after.id);
      load.setData({ items: known ? groups.map((group) => (group.id === after.id ? after : group)) : [...groups, after] });
    }
    setTask(null);
    setDone(message);
  }

  // Every legal entity has its section; a group of an entity the list above does not hold is still shown.
  const entityIds = [...new Set([...entities.list.map(({ id }) => id), ...groups.map((group) => group.legal_entity_id)])];
  const waiting = load.state.status === 'loading' || entities.load.state.status === 'loading';

  return (
    <>
      <PageHeader
        title={t('groups.title')}
        subtitle={t('groups.subtitle')}
        actions={
          mayManage && load.state.status === 'ready' && entityIds.length > 0 ? (
            <Button type="button" onClick={() => open({ what: 'create', entity: entityIds.length === 1 ? entityIds[0]! : '' })}>
              <PlusIcon aria-hidden="true" />
              {t('groups.new')}
            </Button>
          ) : null
        }
      />
      <p className="mb-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('groups.backToRuns')}
        </Link>
        <Link href={PAYROLL_PATHS.calculationSettings()} className="text-primary underline-offset-4 hover:underline">
          {t('calc.companyLink')}
        </Link>
      </p>
      <div ref={doneRef} role="status" aria-live="polite" tabIndex={-1} className="outline-none">
        {done ? (
          <InlineMessage tone="success" className="mb-4">
            {done}
          </InlineMessage>
        ) : null}
      </div>
      {load.state.status === 'failed' ? (
        <ApiFailureState failure={load.state.failure} onRetry={load.reload} />
      ) : waiting ? (
        <LoadingState lines={6} />
      ) : entityIds.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('groups.emptyTitle')} description={t('groups.empty')} />
      ) : (
        entityIds.map((entityId) => (
          <EntityGroups
            key={entityId}
            entity={entities.name(entityId)}
            entityId={entityId}
            groups={groupsOf(groups, entityId)}
            mayManage={mayManage}
            mayPlace={mayPlace}
            onTask={open}
          />
        ))
      )}
      {task?.what === 'create' ? (
        <GroupDialog
          entities={entityIds.map((id) => ({ id, name: entities.name(id) }))}
          defaultEntity={task.entity}
          onClose={() => setTask(null)}
          onSaved={(after) => finished(t('groups.done.created', { name: groupName(after) }), after)}
        />
      ) : task?.what === 'rename' ? (
        <GroupDialog
          group={task.group}
          entities={[]}
          defaultEntity={task.group.legal_entity_id}
          onClose={() => setTask(null)}
          onSaved={(after) => finished(t('groups.done.renamed', { name: groupName(after) }), after)}
        />
      ) : task?.what === 'switch' ? (
        <SwitchGroupDialog
          group={task.group}
          onClose={() => setTask(null)}
          onSaved={(after) => finished(t(after.active ? 'groups.done.on' : 'groups.done.off', { name: groupName(after) }), after)}
        />
      ) : task?.what === 'place' ? (
        <PlaceMemberDialog
          group={task.group}
          entity={entities.name(task.group.legal_entity_id)}
          onClose={() => setTask(null)}
          onPlaced={(message) => finished(message)}
        />
      ) : null}
    </>
  );
}

function EntityGroups({
  entity,
  entityId,
  groups,
  mayManage,
  mayPlace,
  onTask,
}: {
  entity: string;
  entityId: string;
  groups: readonly PayGroup[];
  mayManage: boolean;
  mayPlace: boolean;
  onTask: (task: Task) => void;
}) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const caption = t('groups.caption', { entity });
  return (
    <section aria-labelledby={`pay-groups-${entityId}`} className="mb-8 flex flex-col gap-3">
      <h2 id={`pay-groups-${entityId}`} className="text-lg font-semibold">
        <bdi>{entity}</bdi>
      </h2>
      {groups.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('groups.noneYet')}</p>
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('groups.col.name')}</th>
                <th scope="col" className={thClasses}>{t('groups.col.state')}</th>
                <th scope="col" className={thClasses}>{t('calc.col')}</th>
                {mayManage ? <th scope="col" className={thClasses}>{t('groups.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {groups.map((group) => {
                const button = (what: 'rename' | 'switch' | 'place') => (
                  <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => onTask({ what, group })}>
                    {what === 'rename' ? <PencilIcon aria-hidden="true" /> : what === 'place' ? <UserPlusIcon aria-hidden="true" /> : null}
                    {t(what === 'rename' ? 'groups.rename' : what === 'place' ? 'groups.placeOne' : group.active ? 'groups.turnOff' : 'groups.turnOn')}{' '}
                    <span className="sr-only">{groupName(group)}</span>
                  </Button>
                );
                return (
                  <tr key={group.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <span className="block break-words">
                        <bdi>{group.name_ar}</bdi>
                      </span>
                      <span className="block break-words font-normal text-muted-foreground">
                        {group.name_en ? <bdi lang="en">{group.name_en}</bdi> : t('groups.noEnglish')}
                      </span>
                    </th>
                    <td className={tdClasses}>
                      <span className="inline-flex flex-wrap items-center gap-1.5">
                        {group.is_default ? (
                          <Badge tone="info" icon={StarIcon}>
                            {t('groups.default')}
                          </Badge>
                        ) : null}
                        {group.active ? (
                          <Badge tone="success" icon={CircleCheckIcon}>
                            {t('groups.on')}
                          </Badge>
                        ) : (
                          <Badge tone="muted" icon={CircleMinusIcon}>
                            {t('groups.off')}
                          </Badge>
                        )}
                      </span>
                      {group.is_default || !group.active ? (
                        <span className="mt-1 block text-xs text-muted-foreground">{t(group.is_default ? 'groups.defaultHint' : 'groups.offHint')}</span>
                      ) : null}
                    </td>
                    <td className={tdClasses}>
                      <Link
                        href={PAYROLL_PATHS.calculationSettings(group.id)}
                        className="text-primary underline-offset-4 hover:underline max-md:inline-flex max-md:min-h-11 max-md:items-center"
                      >
                        {t('calc.groupLink')} <span className="sr-only">{groupName(group)}</span>
                      </Link>
                    </td>
                    {mayManage ? (
                      <td className={tdClasses}>
                        <div className="flex flex-wrap gap-2 max-md:flex-col">
                          {button('rename')}
                          {/* The default group is always on (409 DEFAULT_GROUP): the switch is not offered for it. */}
                          {group.is_default ? null : button('switch')}
                          {mayPlace && group.active ? button('place') : null}
                        </div>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
    </section>
  );
}

/** A new group of a legal entity, or (`group`) another name for one. */
function GroupDialog({
  group,
  entities,
  defaultEntity,
  onClose,
  onSaved,
}: {
  group?: PayGroup;
  entities: ReadonlyArray<{ id: string; name: string }>;
  defaultEntity: string;
  onClose: () => void;
  onSaved: (after: PayGroup) => void;
}) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const client = useApiClient();
  const [entityId, setEntityId] = useState(defaultEntity);
  const [nameAr, setNameAr] = useState(group?.name_ar ?? '');
  const [nameEn, setNameEn] = useState(group?.name_en ?? '');
  const [errors, setErrors] = useState<{ entity?: string; name_ar?: string; name_en?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    const arProblem = groupNameProblem(nameAr, { required: true });
    const enProblem = groupNameProblem(nameEn, { required: false });
    const next: typeof errors = {};
    if (!entityId) next.entity = 'groups.err.entityRequired';
    if (arProblem) next.name_ar = `groups.err.${arProblem}`;
    if (enProblem) next.name_en = `groups.err.${enProblem}`;
    // The server keeps a name that is left out, and takes no empty one.
    else if (group?.name_en && !cleanName(nameEn)) next.name_en = 'groups.err.nameEnKept';
    setErrors(next);
    if (Object.keys(next).length > 0) return true;
    const names = { name_ar: cleanName(nameAr), ...(cleanName(nameEn) ? { name_en: cleanName(nameEn) } : {}) };
    if (group && names.name_ar === group.name_ar && (names.name_en ?? null) === (group.name_en ?? null)) {
      onClose();
      return false;
    }
    setSaving(true);
    setFailure(null);
    const outcome = group
      ? await callApi(() => payGroupsApi.update(client, group.id, names))
      : await callApi(() => payGroupsApi.create(client, { legal_entity_id: entityId, ...names }));
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    setSaving(false);
    if (nameTaken(outcome.failure)) {
      setErrors({ name_ar: 'groups.err.nameTaken' });
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={group ? t('groups.form.renameTitle', { name: groupName(group) }) : t('groups.form.newTitle')}
      description={t(group ? 'groups.form.renameHint' : 'groups.form.newHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(group ? 'groups.form.save' : 'groups.form.create')}
    >
      {group ? null : (
        <Field label={t('groups.form.entity')} required error={errors.entity ? t(errors.entity) : undefined}>
          {(control) => (
            <Select
              {...control}
              value={entityId}
              onChange={(event) => {
                setEntityId(event.target.value);
                // A name taken in one legal entity may be free in another.
                setErrors({});
              }}
            >
              <option value="">{t('groups.form.pickEntity')}</option>
              {entities.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('groups.form.nameAr')} required error={errors.name_ar ? t(errors.name_ar) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={nameAr}
            onChange={(event) => {
              setNameAr(event.target.value);
              setErrors((before) => ({ ...before, name_ar: undefined }));
            }}
          />
        )}
      </Field>
      <Field label={t('groups.form.nameEn')} hint={t('groups.form.nameEnHint')} error={errors.name_en ? t(errors.name_en) : undefined}>
        {(control) => (
          <Input
            {...control}
            dir="ltr"
            lang="en"
            value={nameEn}
            onChange={(event) => {
              setNameEn(event.target.value);
              setErrors((before) => ({ ...before, name_en: undefined }));
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}

/** Turning a group off or on again, said before it is done; a refusal names what stands in the way. */
function SwitchGroupDialog({ group, onClose, onSaved }: { group: PayGroup; onClose: () => void; onSaved: (after: PayGroup) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const turnOff = group.active;
  const refusal = turnOffRefusal(failure);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payGroupsApi.update(client, group.id, { active: !turnOff }));
    if (outcome.ok) onSaved(outcome.data);
    else {
      setSaving(false);
      setFailure(outcome.failure);
    }
    return false;
  }

  return (
    <FormDialog
      title={t(turnOff ? 'groups.switch.offTitle' : 'groups.switch.onTitle', { name: groupName(group) })}
      saving={saving}
      // A refusal the screen knows has its own sentence below.
      failure={refusal ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(turnOff ? 'groups.switch.confirmOff' : 'groups.switch.confirmOn')}
      submitVariant={turnOff ? 'destructive' : 'default'}
      dismissLabel={turnOff ? t('groups.switch.keep') : undefined}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal.code === 'GROUP_HAS_UNRUN_MONTHS'
            ? refusal.month
              ? t('groups.refused.GROUP_HAS_UNRUN_MONTHS', { month: monthLabel(refusal.month) })
              : t('groups.refused.unrunNoMonth')
            : t(`groups.refused.${refusal.code}`)}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t(turnOff ? 'groups.switch.offAbout' : 'groups.switch.onAbout')}</p>
      {turnOff ? <p className="text-sm text-muted-foreground">{t('groups.switch.offNeeds')}</p> : null}
    </FormDialog>
  );
}
