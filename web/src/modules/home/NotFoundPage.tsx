import { CompassIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Link } from '@/app/router';
import { EmptyState } from '@/components/states';
import { buttonVariants } from '@/components/ui/button';

/** Any path without a page. */
export function NotFoundPage() {
  const { t } = useTranslation('admin');
  return (
    <>
      <h1 className="sr-only">{t('notFound.title')}</h1>
      <EmptyState
        icon={CompassIcon}
        title={t('notFound.title')}
        description={t('notFound.description')}
        action={
          <Link href="/" className={buttonVariants({ variant: 'outline' })}>
            {t('notFound.home')}
          </Link>
        }
      />
    </>
  );
}
