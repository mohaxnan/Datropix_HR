import { useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { saveBlob } from '@/modules/letters/lettersModel';
import { type RosterFileRefusal, fileRefusalOf, isUnsure, localRefusal } from '@/modules/time/rosterImportModel';
import { peopleApi } from '../peopleApi';
import type { FileUpdateResult } from './fileUpdateModel';

/** The bytes as they were when the file was chosen: what is saved is exactly what was checked. In memory only. */
interface ChosenFile {
  name: string;
  content: ArrayBuffer;
}

type Busy = 'check' | 'commit' | 'rejected';

/** Steps 2 to 4 of the file update: choose → check (nothing saved) → save the same bytes → the rejected rows as a file. */
export function useFileUpdate() {
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [file, setFile] = useState<ChosenFile | null>(null);
  /** The answer with the very bytes it is about: a save sends these, whatever is chosen since. */
  const [checked, setChecked] = useState<{ result: FileUpdateResult; content: ArrayBuffer } | null>(null);
  const result = checked?.result ?? null;
  /** Counts the choices: a slow read (a network folder) of an earlier file must not replace a later one. */
  const choice = useRef(0);
  /** How many files the preview said would change, when it was saved. */
  const [confirmed, setConfirmed] = useState<number | null>(null);
  const [busy, setBusy] = useState<Busy | null>(null);
  const [refusal, setRefusal] = useState<RosterFileRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The last check or save got no answer. */
  const [unsure, setUnsure] = useState<'check' | 'commit' | null>(null);
  const [downloaded, setDownloaded] = useState(false);

  function clear() {
    setRefusal(null);
    setFailure(null);
    setUnsure(null);
    setDownloaded(false);
  }

  async function choose(picked: File) {
    if (busy) return;
    const mine = ++choice.current;
    clear();
    setFile(null);
    setChecked(null);
    const tooLarge = localRefusal(picked.size);
    if (tooLarge) return setRefusal(tooLarge);
    try {
      const content = await picked.arrayBuffer();
      if (mine === choice.current) setFile({ name: picked.name, content });
    } catch {
      if (mine === choice.current) setRefusal({ code: 'UNREADABLE', columns: [] });
    }
  }

  async function send(what: 'check' | 'commit') {
    const content = what === 'check' ? file?.content : checked?.content;
    if (!content || busy) return;
    clear();
    setBusy(what);
    const outcome = await callApi(() => (what === 'check' ? peopleApi.checkFileUpdate(client, content) : peopleApi.commitFileUpdate(client, content)));
    setBusy(null);
    if (outcome.ok) {
      setConfirmed(what === 'commit' ? (result?.changed ?? null) : null);
      setChecked({ result: outcome.data, content });
      return;
    }
    // Whatever was on the screen may no longer be true: only a new check says what is left to save.
    setChecked(null);
    if (isUnsure(outcome.failure)) return setUnsure(what);
    const ofFile = fileRefusalOf(outcome.failure);
    if (ofFile) setRefusal(ofFile);
    else setFailure(outcome.failure);
  }

  async function downloadRejected() {
    if (!checked || busy) return;
    clear();
    setBusy('rejected');
    const outcome = await callApi<unknown>(() => peopleApi.rejectedFileUpdateRows(client, checked.content));
    setBusy(null);
    if (!outcome.ok) return setFailure(outcome.failure);
    saveBlob(`employee-file-update-rejected-${today}.xlsx`, outcome.data as Blob);
    setDownloaded(true);
  }

  return { file, result, confirmed, busy, refusal, failure, unsure, downloaded, choose, check: () => send('check'), commit: () => send('commit'), downloadRejected };
}

export type FileUpdate = ReturnType<typeof useFileUpdate>;
