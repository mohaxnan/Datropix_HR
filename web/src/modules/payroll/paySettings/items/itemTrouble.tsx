import { type ReactNode, useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** What stands in the way, said in the open dialog. */
export function Alert({ children, tone = 'warning' }: { children: ReactNode; tone?: 'warning' | 'danger' }) {
  return (
    <InlineMessage tone={tone} role="alert">
      {children}
    </InlineMessage>
  );
}

/** What is not one of the two good ends of a change: said in the open dialog. `refused`: the sentence for each code of the server. */
export function useTrouble(refused: Readonly<Record<string, string>>) {
  const { t } = usePayrollTranslation();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const own = failure?.details.map(({ code }) => refused[code]).find(Boolean) ?? null;
  return {
    /** For the dialog: a refusal that has no sentence of its own here. */
    failure: own ? null : failure,
    message: own ? <Alert tone="danger">{t(own)}</Alert> : notice ? <Alert>{notice}</Alert> : null,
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
