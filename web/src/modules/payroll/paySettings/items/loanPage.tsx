import { PlusIcon } from 'lucide-react';
import { type ReactNode, createContext, useContext, useEffect, useLayoutEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { Link, useLocationSearch } from '@/app/router';
import { buttonVariants } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useSettingsGroup } from '../settingsGroup';
import { NEW_ITEM, loanTypeHref } from './itemPaths';

/**
 * Places of the loans tab that the list of types fills: it knows the types and who may change them. The list stays as it is, out of
 * sight, while the page of a type is open.
 */
export const LoanPlaces = createContext<{ page: HTMLElement | null; action: HTMLElement | null; onAction: (place: HTMLElement | null) => void; onPage: (open: boolean) => void }>({
  page: null,
  action: null,
  onAction: () => undefined,
  onPage: () => undefined,
});

export const useAskedType = () => new URLSearchParams(useLocationSearch()).get('item');

/** The page of a type, in the place of the whole tab. */
export function InPlaceOfTab({ children }: { children: ReactNode }) {
  const { page, onPage } = useContext(LoanPlaces);
  useLayoutEffect(() => {
    onPage(true);
    return () => onPage(false);
  }, [onPage]);
  return page ? createPortal(children, page) : null;
}

/** "Add a loan type" in the head of the card. */
export function AddTypeLink() {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  const { action } = useContext(LoanPlaces);
  return action
    ? createPortal(
        <Link href={keep(loanTypeHref(NEW_ITEM))} data-form-of={NEW_ITEM} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
          <PlusIcon aria-hidden="true" />
          {t('paySettings.loans.types.add')}
        </Link>,
        action,
      )
    : null;
}

/** Back from the page of a type: the focus goes to what the list says, else to the link that opened the page. */
export function useBackFromPage(asked: string | null, said: object | null, message: { current: HTMLElement | null }, clear: () => void) {
  const left = useRef<string | null>(null);
  const tell = useRef({ clear });
  useEffect(() => {
    tell.current = { clear };
  });
  useEffect(() => {
    if (asked) {
      if (asked !== left.current) tell.current.clear();
    } else if (said) message.current?.focus();
    else if (left.current) document.querySelector<HTMLElement>(`[data-form-of="${CSS.escape(left.current)}"]`)?.focus();
    left.current = asked;
  }, [asked, said, message]);
}
