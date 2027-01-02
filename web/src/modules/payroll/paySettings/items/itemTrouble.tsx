import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { TRIPS_PATHS } from '@/modules/trips/paths';
import { mayOpenTrips } from '@/modules/trips/ways';
import { isolated } from '../../formula/formulaModel';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useItemName } from './itemName';
import { isAttendanceItem } from './itemPaths';

/** The ready addition the approved trips of the employees are paid as. */
export const BUSINESS_TRIP = 'ADD_READY_BUSINESS_TRIP';

/** What stands in the way, said in the open dialog. */
export function Alert({ children, tone = 'warning' }: { children: ReactNode; tone?: 'warning' | 'danger' }) {
  return (
    <InlineMessage tone={tone} role="alert">
      {children}
    </InlineMessage>
  );
}

/** A number that came with a refusal as the code of a field of its own. */
export const countIn = (failure: ApiFailure | null, name: 'employee_count' | 'run_count' | 'trip_count') => Number(failure?.details.find(({ field }) => field === name)?.code ?? 0);

/** The items whose formula names this one, by the refusal IN_FORMULA. */
const inFormulaOf = (failure: ApiFailure | null) =>
  failure?.details.some(({ code }) => code === 'IN_FORMULA') ? [...new Set(failure.details.flatMap(({ field }) => (field.startsWith('formula_of:') ? [field.slice('formula_of:'.length)] : [])))] : null;

/**
 * What is not one of the two good ends of a change: said in the open dialog. `refused`: the sentence for each code of the server.
 * `items`: those on the screen, to name the ones whose formula stands in the way.
 */
export function useTrouble(refused: Readonly<Record<string, string>>, items: readonly PayItem[] = []) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  const { can } = usePermissions();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const users = inFormulaOf(failure);
  const named = [...items.filter(({ code }) => users?.includes(code)).map(nameOf), ...(users ?? []).filter(isAttendanceItem).map((code) => t(`line.${code}`))].map((name) => `«${isolated(name)}»`);
  const refusal = failure?.details.map(({ code }) => refused[code]).find(Boolean);
  const trips = failure?.details.some(({ code }) => code === 'IN_OPEN_TRIPS') ?? false;
  const own = users
    ? named.length > 0
      ? t('paySettings.items.refused.inFormula', { names: named.join(t('paySettings.items.form.and')) })
      : t('paySettings.items.refused.inSomeFormula')
    : refusal
      ? // How many people or trips it is about, where the answer says it.
        t(refusal, { n: countIn(failure, trips ? 'trip_count' : 'employee_count') })
      : null;
  return {
    /** For the dialog: a refusal that has no sentence of its own here. */
    failure: own ? null : failure,
    message: (
      <>
        {notice ? <Alert>{notice}</Alert> : null}
        {own ? (
          <Alert tone="danger">
            {own}
            {trips && mayOpenTrips(can) ? (
              <>
                {' '}
                <Link href={TRIPS_PATHS.manage} className="underline underline-offset-4 hover:no-underline">
                  {t('paySettings.items.refused.openTrips')}
                </Link>
              </>
            ) : null}
          </Alert>
        ) : null}
      </>
    ),
    clear() {
      setFailure(null);
      setNotice(null);
    },
    setFailure,
    setNotice,
    /** No answer came. `twice`: trying again is safe, the server knows the item. */
    lost: (outcome: 'notSaved' | 'unknown') => setNotice(t(`paySettings.items.lost.${outcome}`)),
  };
}
