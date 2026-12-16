import { MailIcon, PencilIcon, PhoneIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import type { LoadState } from '@/lib/apiResult';
import { Ltr } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { EmployeeContact } from './fileApi';
import { AddButton } from './fileUi';
import { contactLinkClasses, mailHref, telHref } from './links';

/** Under the name in every tab: tap to write or to call him at work. */
export function ContactLine({ state, reload, onEdit }: { state: LoadState<EmployeeContact>; reload: () => void; onEdit?: () => void }) {
  const { t } = usePeopleTranslation();
  if (state.status === 'loading') return <div aria-hidden="true" className="mb-6 h-6 w-1/3 rounded-input bg-muted" />;
  if (state.status === 'failed') {
    // Somebody who may not see it sees the rest of the file as before.
    return state.failure.kind === 'denied' ? null : (
      <div className="mb-6 flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
        {t('file.contact.failed')}
        <Button variant="outline" size="sm" onClick={reload}>
          {t('org.headless.retry')}
        </Button>
      </div>
    );
  }
  const { work_email: email, work_phone: phone, work_phone_extension: extension } = state.data;
  return (
    <div className="mb-6 flex flex-wrap items-center gap-x-5 gap-y-2 text-sm">
      {email ? (
        <a href={mailHref(email)} className={contactLinkClasses}>
          <MailIcon className="size-4 shrink-0" aria-hidden="true" />
          <span className="sr-only">{t('file.contact.email')}</span>{' '}
          <bdi dir="ltr" className="break-all">
            {email}
          </bdi>
        </a>
      ) : null}
      {phone ? (
        <a href={telHref(phone, extension)} className={contactLinkClasses}>
          <PhoneIcon className="size-4 shrink-0" aria-hidden="true" />
          <span className="sr-only">{t('file.contact.phone')}</span> <Ltr>{phone}</Ltr>
          {extension ? (
            <span>
              {t('file.contact.extension')} <Ltr>{extension}</Ltr>
            </span>
          ) : null}
        </a>
      ) : null}
      {email || phone ? (
        onEdit ? (
          <Button variant="ghost" size="sm" onClick={onEdit}>
            <PencilIcon aria-hidden="true" />
            {t('file.contact.edit')}
          </Button>
        ) : null
      ) : (
        <>
          <span className="text-muted-foreground">{t('file.contact.missing')}</span>
          {onEdit ? <AddButton label={t('file.contact.add')} onClick={onEdit} /> : null}
        </>
      )}
    </div>
  );
}
