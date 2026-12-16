import {
  BriefcaseIcon,
  ChevronLeftIcon,
  FileTextIcon,
  GraduationCapIcon,
  HistoryIcon,
  type LucideIcon,
  NetworkIcon,
  PackageIcon,
  ScaleIcon,
  UserIcon,
  WalletIcon,
} from 'lucide-react';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { FirstPage } from './FirstPage';

const SECTIONS = [
  { key: 'personal', icon: UserIcon },
  { key: 'job', icon: NetworkIcon },
  { key: 'qualifications', icon: GraduationCapIcon },
  { key: 'documents', icon: FileTextIcon },
  { key: 'contract', icon: BriefcaseIcon },
  { key: 'pay', icon: WalletIcon },
  { key: 'custody', icon: PackageIcon },
  { key: 'discipline', icon: ScaleIcon },
  { key: 'history', icon: HistoryIcon },
] as const satisfies ReadonlyArray<{ key: string; icon: LucideIcon }>;

/** A section of the file the summary leads to (each one is a tab). */
export type FileSection = (typeof SECTIONS)[number]['key'];

/**
 * The first tab of the file: the person today (T-0210), and below it everything the file holds in plain
 * words, so nobody has to know which tab a thing is in. Private parts are only named here, never opened.
 */
export function FileOverview({
  employeeId,
  mayWrite,
  onOpen,
}: {
  employeeId: string;
  mayWrite: boolean;
  onOpen: (section: FileSection) => void;
}) {
  const { t } = usePeopleTranslation();
  return (
    <div className="flex flex-col gap-6">
      <FirstPage employeeId={employeeId} mayWrite={mayWrite} onOpen={onOpen} />
      <section aria-labelledby="file-contents" className="flex flex-col gap-3">
        <h2 id="file-contents" className="text-base font-semibold">
          {t('file.contents.title')}
        </h2>
        <ul className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {SECTIONS.map(({ key, icon: Icon }) => (
            <li key={key} className="flex">
              <button
                type="button"
                onClick={() => onOpen(key)}
                className={cn(
                  'flex w-full items-start gap-3 rounded-card border border-border bg-card p-4 text-start transition-colors hover:bg-accent',
                  focusRingClasses,
                )}
              >
                <Icon className="mt-0.5 size-5 shrink-0 text-primary" aria-hidden="true" />
                <span className="flex min-w-0 grow flex-col gap-1">
                  <span className="text-sm font-medium">{t(`profile.tab.${key}`)}</span>{' '}
                  <span className="text-xs text-muted-foreground">{t(`file.contents.${key}`)}</span>
                </span>
                <ChevronLeftIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground ltr:rotate-180" aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
