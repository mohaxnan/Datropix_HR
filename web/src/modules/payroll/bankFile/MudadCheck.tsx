import { useState } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import {
  type MudadCheck as MudadCheckData,
  type MudadFinding,
  type MudadLevel,
  WAGE_TYPES,
  type WageType,
  findingFix,
  findingsByLevel,
  peopleAt,
} from './bankFileModel';

const LEVEL_TONE: Record<MudadLevel, 'danger' | 'warning' | 'info'> = {
  ERROR: 'danger',
  VIOLATION: 'danger',
  ALERT: 'warning',
  UNCHECKED: 'info',
};

/**
 * What Mudad will say of the bank-processed file, as far as the system can tell before the file goes to the bank
 * (T-0244 S9a, knowledge §8.2): read only, nothing is sent to Mudad or GOSI. A section that opens on demand and reads
 * the check only then; the run page shows it to payroll readers once the run is calculated.
 */
export function MudadCheckSection({ run, outdated }: { run: Pick<PayrollRun, 'id'>; outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const [wageType, setWageType] = useState<WageType>('WAGES');
  return (
    <details className="mb-6 rounded-card border border-border bg-card" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer rounded-card px-4 py-3 font-semibold focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('mudad.title')}
        <span className="ms-2 text-sm font-normal text-muted-foreground">{t('mudad.hint')}</span>
      </summary>
      {open ? (
        <div className="flex flex-col gap-4 border-t border-border px-4 py-4">
          <p className="text-sm text-muted-foreground">{t('mudad.about')}</p>
          <Field label={t('bankFile.wageType')} hint={t('mudad.wageTypeHint')} className="max-w-xs">
            {(control) => (
              <Select {...control} name="mudad_wage_type" value={wageType} onChange={(event) => setWageType(event.target.value as WageType)}>
                {WAGE_TYPES.map((type) => (
                  <option key={type} value={type}>
                    {t(`bankFile.wage.${type}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {outdated ? (
            <InlineMessage tone="warning" role="status">
              {t('mudad.outdated')}
            </InlineMessage>
          ) : null}
          <MudadCheckBody key={wageType} runId={run.id} wageType={wageType} />
        </div>
      ) : null}
    </details>
  );
}

function MudadCheckBody({ runId, wageType }: { runId: string; wageType: WageType }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const check = useApiLoad(() => payrollApi.mudadCheck(client, runId, wageType), [client, runId, wageType]);
  if (check.state.status === 'loading') return <LoadingState lines={3} label={t('mudad.loading')} />;
  if (check.state.status === 'failed') {
    const failure = check.state.failure;
    if (failure.kind === 'denied') return <InlineMessage tone="info" role="status">{t('mudad.denied')}</InlineMessage>;
    if (failure.code === 'NOT_FOUND') return <InlineMessage tone="warning" role="status">{t('runSummary.notFound')}</InlineMessage>;
    if (failure.details.some((detail) => detail.code === 'NOT_CALCULATED')) {
      return <InlineMessage tone="info" role="status">{t('mudad.notCalculated')}</InlineMessage>;
    }
    return (
      <div role="alert" className="flex flex-wrap items-center gap-3">
        <InlineMessage tone="danger">{t('mudad.failed')}</InlineMessage>
        <Button type="button" variant="outline" size="sm" onClick={check.reload}>
          {t('runSummary.retry')}
        </Button>
      </div>
    );
  }
  return <MudadFindings check={check.state.data} runId={runId} />;
}

function MudadFindings({ check, runId }: { check: MudadCheckData; runId: string }) {
  const { t } = usePayrollTranslation();
  const directory = useEmployeeDirectory();
  const groups = findingsByLevel(check.findings);
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm" role="status">
        {t('mudad.inFile', { n: check.people_in_file })}
      </p>
      {groups.length === 0 ? (
        <InlineMessage tone="success" role="status">
          {t('mudad.nothing')}
        </InlineMessage>
      ) : (
        groups.map(({ level, findings }) => (
          <section key={level} data-mudad-level={level} aria-labelledby={`mudad-${level}`}>
            <InlineMessage tone={LEVEL_TONE[level]}>
              <h3 id={`mudad-${level}`} className="font-semibold">
                {t(`mudad.level.${level}`, { n: peopleAt(findings) })}
              </h3>
              <p className="text-sm">{t(`mudad.levelHelp.${level}`)}</p>
            </InlineMessage>
            <ul className="mt-2 flex flex-col divide-y divide-border rounded-card border border-border">
              {findings.map((finding) => (
                <FindingRow key={`${finding.employee_id}:${finding.code}`} finding={finding} runId={runId} name={directory.name(finding.employee_id)} />
              ))}
            </ul>
          </section>
        ))
      )}
    </div>
  );
}

function FindingRow({ finding, runId, name }: { finding: MudadFinding; runId: string; name: string }) {
  const { t } = usePayrollTranslation();
  const fix = findingFix(finding, runId);
  const reason = finding.skip_reason ? t(`wps.reason.${finding.skip_reason}`, { defaultValue: t('wps.reasonUnknown') }) : '';
  return (
    <li data-mudad-code={finding.code} className="flex flex-col gap-1 p-3 text-sm sm:flex-row sm:items-start sm:justify-between sm:gap-4">
      <div className="flex flex-col gap-1">
        <p className="font-medium">
          {name ? <>{name} </> : null}
          <bdi dir="ltr" className="font-mono text-muted-foreground">
            {finding.employee_code}
          </bdi>
        </p>
        <p>{t(`mudad.code.${finding.code}`, { defaultValue: t('mudad.codeUnknown'), reason })}</p>
        {finding.value !== null || finding.limit !== null ? (
          <p className="text-muted-foreground">
            {finding.value !== null ? (
              <span className="me-4">
                {t(`mudad.value.${finding.code}`, { defaultValue: t('mudad.valueAny') })} <Sar halalas={finding.value} unit />
              </span>
            ) : null}
            {finding.limit !== null ? (
              <span>
                {t(`mudad.limit.${finding.code}`, { defaultValue: t('mudad.limitAny') })} <Sar halalas={finding.limit} unit />
              </span>
            ) : null}
          </p>
        ) : null}
      </div>
      <div className="flex shrink-0 flex-col gap-1">
        {fix ? (
          <Link href={fix.href} className="font-medium text-primary underline underline-offset-4">
            {t(fix.label)}
          </Link>
        ) : null}
        {/* Paid in cash: the company records its exemption, or the person is paid through a bank instead. */}
        {finding.code === 'CASH_NOT_EXEMPT' ? (
          <Link href={PEOPLE_PATHS.employeePay(finding.employee_id)} className="font-medium text-primary underline underline-offset-4">
            {t('mudad.fix.salaryDestination')}
          </Link>
        ) : null}
      </div>
    </li>
  );
}
