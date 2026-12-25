import { SmartphoneIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { ApiFailureState, LoadingState, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice } from '@/modules/approvals/approvalsUi';
import { saudiDateOf } from '@/modules/time/timeModel';
import { RELEASE_REASON, isReleasable, releaseReasonError } from '@/modules/time/punchPlaces/punchFactsModel';
import { type EmployeeDevice, punchPlacesApi } from '@/modules/time/punchPlaces/punchPlacesApi';
import { useTimeTranslation } from '@/modules/time/useTimeTranslation';

const P = 'punchPlaces.employeeDevices';

/**
 * Employee file → attendance: his punch phones (T-0242 W3, card §5). Shown only to the holder of `time.device.manage`;
 * the server checks that right and the reach on the employee again (out of reach, another company's or unknown: 404,
 * shown as "not available"). Label, system, bound since and last used DATE only (never a time: no movement history),
 * and "release" with a required reason for the bound phone. No key or hash ever reaches the screen.
 */
export function EmployeeDevicesPanel({ employeeId }: { employeeId: string }) {
  const canManage = usePermissions().can(PERMISSION.timeDeviceManage);
  return canManage ? <DevicesSection employeeId={employeeId} /> : null;
}

function DevicesSection({ employeeId }: { employeeId: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const devices = useApiLoad(() => punchPlacesApi.listDevices(client, employeeId), [client, employeeId]);
  const [releasing, setReleasing] = useState<EmployeeDevice | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const heading = (
    <h3 id="punch-devices-title" className="text-base font-semibold">
      {t(`${P}.title`)}
    </h3>
  );

  let body: ReactNode;
  if (devices.state.status === 'loading') body = <LoadingState lines={2} />;
  else if (devices.state.status === 'failed') {
    const failed = devices.state.failure;
    // 403: the session's rights changed since the screen was drawn; the section has nothing to say.
    if (failed.kind === 'denied') return null;
    body =
      failed.code === 'NOT_FOUND' ? (
        <StatePanel icon={SmartphoneIcon} title={t(`${P}.notFoundTitle`)} description={t(`${P}.notFound`)} />
      ) : (
        <ApiFailureState failure={failed} onRetry={devices.reload} headingLevel={3} />
      );
  } else {
    const { items, mode } = devices.state.data;
    body = (
      <>
        <p className="text-sm text-muted-foreground">{t(`${P}.mode`, { mode: t(`punchPlaces.devices.mode.${mode}.title`) })}</p>
        {items.length === 0 ? (
          <p className="text-sm">{t(`${P}.none`)}</p>
        ) : (
          <ul aria-label={t(`${P}.title`)} className="flex flex-col gap-2">
            {items.map((item) => {
              const { device } = item;
              const label = device.label ?? t(`${P}.unnamed`);
              return (
                <li key={device.id} aria-label={label} className="flex flex-wrap items-start justify-between gap-3 rounded-card border border-border p-3 text-sm">
                  <div className="flex flex-col gap-1">
                    <span className="font-medium">
                      {label}
                      {device.platform ? ` · ${t(`${P}.platform.${device.platform}`)}` : ''}
                    </span>
                    <span>{t(`${P}.status.${device.status}`)}</span>
                    {device.status === 'PENDING' ? <span className="text-muted-foreground">{t(`${P}.pending`)}</span> : null}
                    {device.bound_at ? (
                      <span className="text-muted-foreground">{t(`${P}.boundSince`, { date: dates.civil(saudiDateOf(device.bound_at)) })}</span>
                    ) : null}
                    {device.last_seen_on ? (
                      <span className="text-muted-foreground">{t(`${P}.lastSeen`, { date: dates.civil(device.last_seen_on) })}</span>
                    ) : null}
                    {device.ended_at ? (
                      <span className="text-muted-foreground">{t(`${P}.endedOn`, { date: dates.civil(saudiDateOf(device.ended_at)) })}</span>
                    ) : null}
                    {item.release_reason ? <span className="text-muted-foreground">{t(`${P}.reasonWas`, { reason: item.release_reason })}</span> : null}
                  </div>
                  {isReleasable(device.status) ? (
                    <Button type="button" size="sm" variant="outline" onClick={() => setReleasing(item)} aria-label={t(`${P}.releaseOf`, { label })}>
                      {t(`${P}.release`)}
                    </Button>
                  ) : null}
                </li>
              );
            })}
          </ul>
        )}
      </>
    );
  }

  return (
    <section aria-labelledby="punch-devices-title" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      {heading}
      <Notice text={notice} />
      {body}
      {releasing ? (
        <ReleaseDialog
          employeeId={employeeId}
          item={releasing}
          onClose={() => setReleasing(null)}
          onDone={(message) => {
            setReleasing(null);
            setNotice(message);
            devices.reload();
          }}
        />
      ) : null}
    </section>
  );
}

/** Release the bound phone: a reason is required (3–300 characters), kept on the row, never audited as text. */
function ReleaseDialog({
  employeeId,
  item,
  onClose,
  onDone,
}: {
  employeeId: string;
  item: EmployeeDevice;
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const label = item.device.label ?? t(`${P}.unnamed`);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const problem = releaseReasonError(reason);
    if (problem) {
      setError(t(`${P}.${problem}`, RELEASE_REASON));
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() => punchPlacesApi.releaseDevice(client, employeeId, item.device.id, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      onDone(t(`${P}.released`));
      return false;
    }
    const codes = [outcome.failure.code, ...outcome.failure.details.map((detail) => detail.code)];
    if (outcome.failure.details.some((detail) => detail.field === 'reason')) {
      setError(t(`${P}.reasonLength`, RELEASE_REASON));
      return true;
    }
    // Released or replaced meanwhile, or the employee is out of reach now: say so and show the list as it is.
    if (codes.includes('NOT_ACTIVE')) {
      onDone(t(`${P}.notActive`));
      return false;
    }
    if (outcome.failure.code === 'NOT_FOUND') {
      onDone(t(`${P}.gone`));
      return false;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t(`${P}.releaseTitle`, { label })}
      description={t(`${P}.releaseBody`)}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(error)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`${P}.release`)}
      submitVariant="destructive"
    >
      <Field label={t(`${P}.reason`)} required hint={t(`${P}.reasonHint`, RELEASE_REASON)} error={error}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={3}
            maxLength={RELEASE_REASON.max}
            className="w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
            value={reason}
            onChange={(event) => {
              setReason(event.target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
