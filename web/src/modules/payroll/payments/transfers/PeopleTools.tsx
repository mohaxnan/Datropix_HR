import { ListFilterIcon, XIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input } from '@/components/ui/field';
import { FilterFields } from '../../RunTableView';
import { useTransfersTranslation } from './useTransfersTranslation';
import type { usePeopleFilter } from './transfersUi';

/** Search and filters above a list of people. */
export function PeopleTools({ list }: { list: Omit<ReturnType<typeof usePeopleFilter>, 'fact' | 'shown'> }) {
  const { t } = useTransfersTranslation();
  const [open, setOpen] = useState(false);
  return (
    <div className="mb-3 flex flex-wrap items-end gap-3">
      <Field label={t('facts.search')} className="w-72 max-md:w-full">
        {(control) => <Input {...control} type="search" value={list.query} onChange={({ target }) => list.setQuery(target.value)} />}
      </Field>
      <Button type="button" variant="outline" className="max-md:h-11" aria-expanded={open} onClick={() => setOpen((was) => !was)}>
        <ListFilterIcon aria-hidden="true" />
        {t('view.filter')}
        {list.active > 0 ? ` (${list.active})` : null}
      </Button>
      {list.active > 0 || list.query ? (
        <Button type="button" variant="ghost" className="max-md:h-11" onClick={list.clear}>
          <XIcon aria-hidden="true" />
          {t('transfers.clear')}
        </Button>
      ) : null}
      {open ? <FilterFields facts={list.facts} filters={list.filters} options={list.options} onFilters={list.setFilters} /> : null}
    </div>
  );
}
