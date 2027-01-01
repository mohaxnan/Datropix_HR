import { usePick } from '@/modules/approvals/approvalsUi';
import type { RunEstablishment } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** What is not known is a dash and the reason beside it, never a zero (T-0278 S11). */
export const NoValue = ({ why }: { why: string }) => (
  <span className="font-normal text-muted-foreground">
    — <span className="text-xs">{why}</span>
  </span>
);

/** Where somebody is registered for social insurance, and its number. Who may not read the company's data is not told that one is missing. */
export function Establishment({ establishment, mayReadNumber }: { establishment: RunEstablishment; mayReadNumber: boolean }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const name = pick(establishment.name_ar, establishment.name_en);
  const number = establishment.gosi_registration_no;
  return (
    <>
      <span className="block max-w-56 truncate" title={name}>
        {name}
      </span>
      {number || mayReadNumber ? (
        <span className="block text-xs font-normal text-muted-foreground">
          {number ? (
            <>
              {t('facts.registrationNo')} <bdi dir="ltr">{number}</bdi>
            </>
          ) : (
            t('facts.none.registrationNo')
          )}
        </span>
      ) : null}
    </>
  );
}
