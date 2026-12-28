import { CircleCheckIcon, CircleMinusIcon, FileCogIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useAudienceSummary } from '@/modules/approvals/designer/designerUi';
import { KindDialog } from './KindDialog';
import { WordingDialog } from './WordingDialog';
import { ClassBadge } from './WordingFields';
import { PROTECTED_CLASSES } from './kindsModel';
import { lettersApi } from './lettersApi';
import { LETTER_LANGUAGES, type LetterKind, type LetterLanguage } from './lettersTypes';
import { tdClasses, thClasses } from './lettersUi';
import { useLettersTranslation } from './useLettersTranslation';

type Open = { form: 'kind'; kind: LetterKind | null } | { form: 'wording'; kind: LetterKind; language: LetterLanguage } | null;

/**
 * `/admin/letter-templates`: the kinds of letters the company issues, built-in and its own (T-0176 S3). A kind is
 * switched off, never deleted.
 */
export function LetterTemplatesPage() {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const pick = usePick();
  const mayManage = usePermissions().can(PERMISSION.lettersTemplateManage);
  const audienceSummary = useAudienceSummary();
  const kinds = useApiLoad(() => lettersApi.kinds(client), [client]);
  const [open, setOpen] = useState<Open>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [switching, setSwitching] = useState<string | null>(null);
  const [failed, setFailed] = useState<{ code: string; failure: ApiFailure } | null>(null);

  const items = kinds.state.status === 'ready' ? kinds.state.data.items : [];
  const nameOf = (kind: LetterKind) => pick(kind.name_ar, kind.name_en);

  function put(kind: LetterKind) {
    const known = items.some((item) => item.code === kind.code);
    kinds.setData({ items: known ? items.map((item) => (item.code === kind.code ? kind : item)) : [...items, kind] });
  }

  async function toggle(kind: LetterKind) {
    setSwitching(kind.code);
    setFailed(null);
    setNotice(null);
    const outcome = await callApi(() => lettersApi.updateKind(client, kind.code, { enabled: !kind.enabled }));
    setSwitching(null);
    if (!outcome.ok) {
      setFailed({ code: kind.code, failure: outcome.failure });
      return;
    }
    put(outcome.data);
    setNotice(t(outcome.data.enabled ? 'kinds.turnedOn' : 'kinds.turnedOff', { name: nameOf(kind) }));
  }

  async function wordingSaved(kind: LetterKind, language: LetterLanguage, version: number | null) {
    setOpen(null);
    const names = { language: t(`kinds.wordingFor.${language}`), name: nameOf(kind) };
    setNotice(version === null ? t('wording.savedPlain', names) : t('wording.saved', { ...names, n: version }));
    // The version count and the classes the letter prints changed with it.
    const outcome = await callApi(() => lettersApi.kinds(client));
    if (outcome.ok) kinds.setData(outcome.data);
    else kinds.reload();
  }

  return (
    <>
      <PageHeader title={t('templates.title')} subtitle={t('templates.subtitle')} />
      <Notice text={notice} />
      {mayManage && kinds.state.status === 'ready' ? (
        <div className="mb-4">
          <Button type="button" onClick={() => setOpen({ form: 'kind', kind: null })}>
            <PlusIcon aria-hidden="true" />
            {t('kinds.new')}
          </Button>
        </div>
      ) : null}
      {kinds.state.status === 'loading' ? <LoadingState lines={8} /> : null}
      {kinds.state.status === 'failed' ? <ApiFailureState failure={kinds.state.failure} onRetry={kinds.reload} /> : null}
      {kinds.state.status === 'ready' && items.length === 0 ? (
        <EmptyState icon={FileCogIcon} title={t('templates.emptyTitle')} description={t('templates.empty')} />
      ) : null}
      {items.length > 0 ? (
        <TableRegion label={t('templates.caption')}>
          <table className="stack-table w-full text-sm">
            <caption className="sr-only">{t('templates.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('kinds.col.kind')}</th>
                <th scope="col" className={thClasses}>{t('kinds.col.state')}</th>
                <th scope="col" className={thClasses}>{t('kinds.col.who')}</th>
                <th scope="col" className={thClasses}>{t('kinds.col.versions')}</th>
                <th scope="col" className={thClasses}>{t('kinds.col.actions')}</th>
              </tr>
            </thead>
            <tbody>
              {items.map((kind) => {
                const name = nameOf(kind);
                const prints = PROTECTED_CLASSES.filter((cls) => kind.field_classes.includes(cls));
                const action = (label: string) => `${label}: ${name}`;
                return (
                  <tr key={kind.code} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      {name}
                      <span className="block text-xs font-normal text-muted-foreground">{t(`kinds.origin.${kind.origin}`)}</span>
                      {prints.length > 0 ? (
                        <span className="mt-1 flex flex-wrap items-center gap-1 text-xs font-normal">
                          {t('kinds.prints')}
                          {prints.map((cls) => (
                            <ClassBadge key={cls} cls={cls} />
                          ))}
                        </span>
                      ) : null}
                    </th>
                    <td data-label={t('kinds.col.state')} className={tdClasses}>
                      <Badge tone={kind.enabled ? 'success' : 'muted'} icon={kind.enabled ? CircleCheckIcon : CircleMinusIcon}>
                        {t(kind.enabled ? 'kinds.on' : 'kinds.off')}
                      </Badge>
                    </td>
                    <td data-label={t('kinds.col.who')} className={tdClasses}>
                      {audienceSummary(kind.audience)}
                      {kind.self_service ? null : <span className="block text-xs text-muted-foreground">{t('kinds.hrOnly')}</span>}
                    </td>
                    <td data-label={t('kinds.col.versions')} className={tdClasses}>
                      {LETTER_LANGUAGES.map((language) => (
                        <span key={language} className="block">
                          {t(`language.${language}`)}: {t('kinds.versionCount', { count: (language === 'AR' ? kind.versions.ar : kind.versions.en) ?? 0 })}
                        </span>
                      ))}
                    </td>
                    <td className={tdClasses}>
                      <div className="flex flex-wrap gap-2">
                        {LETTER_LANGUAGES.map((language) => (
                          <Button
                            key={language}
                            type="button"
                            size="sm"
                            variant="outline"
                            aria-label={action(t(`kinds.wordingFor.${language}`))}
                            onClick={() => setOpen({ form: 'wording', kind, language })}
                          >
                            {t(`kinds.wordingFor.${language}`)}
                          </Button>
                        ))}
                        {mayManage ? (
                          <>
                            <Button type="button" size="sm" variant="outline" aria-label={action(t('kinds.settings'))} onClick={() => setOpen({ form: 'kind', kind })}>
                              {t('kinds.settings')}
                            </Button>
                            <Button
                              type="button"
                              size="sm"
                              variant="ghost"
                              disabled={switching !== null}
                              aria-label={action(t(kind.enabled ? 'kinds.turnOff' : 'kinds.turnOn'))}
                              onClick={() => void toggle(kind)}
                            >
                              {switching === kind.code ? t('kinds.switching') : t(kind.enabled ? 'kinds.turnOff' : 'kinds.turnOn')}
                            </Button>
                          </>
                        ) : null}
                      </div>
                      {failed?.code === kind.code ? (
                        <div className="mt-2">
                          <SaveFailureMessage failure={failed.failure} />
                        </div>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      ) : null}
      {open?.form === 'kind' ? (
        <KindDialog
          kind={open.kind}
          onClose={() => setOpen(null)}
          onSaved={(kind) => {
            put(kind);
            setNotice(t(open.kind ? 'kinds.saved' : 'kinds.created', { name: nameOf(kind) }));
            setOpen(null);
          }}
        />
      ) : null}
      {open?.form === 'wording' ? (
        <WordingDialog
          key={`${open.kind.code}/${open.language}`}
          kind={open.kind}
          language={open.language}
          mayManage={mayManage}
          onClose={() => setOpen(null)}
          onSaved={(version) => void wordingSaved(open.kind, open.language, version)}
        />
      ) : null}
    </>
  );
}
