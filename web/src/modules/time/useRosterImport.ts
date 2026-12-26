import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { saveBlob } from '@/modules/letters/lettersModel';
import { type RosterFileRefusal, fileRefusalOf, isUnsure, localRefusal } from './rosterImportModel';
import { scheduleApi } from './scheduleApi';
import type { RosterImportResult } from './scheduleTypes';

interface ChosenFile {
  name: string;
  /** The content as it was when the file was chosen: the rejected rows are asked for the same bytes that were uploaded. */
  content: ArrayBuffer;
}

type Busy = 'template' | 'upload' | 'rejected';

/** The roster from one Excel file (T-0262 S2): template → choose → upload (drafts only) → the rejected rows as a file. */
export function useRosterImport() {
  const client = useApiClient();
  const [file, setFile] = useState<ChosenFile | null>(null);
  const [result, setResult] = useState<RosterImportResult | null>(null);
  const [busy, setBusy] = useState<Busy | null>(null);
  const [downloaded, setDownloaded] = useState<'template' | 'rejected' | null>(null);
  const [refusal, setRefusal] = useState<RosterFileRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The last upload got no answer: its drafts may be written. */
  const [unsure, setUnsure] = useState(false);
  /** Drafts were (or may have been) written by this dialog: the roster is read again when it closes. */
  const [touched, setTouched] = useState(false);

  function begin(next: Busy) {
    setBusy(next);
    setDownloaded(null);
    setRefusal(null);
    setFailure(null);
  }

  function refuse(found: ApiFailure) {
    const ofFile = fileRefusalOf(found);
    if (ofFile) setRefusal(ofFile);
    else setFailure(found);
  }

  async function choose(picked: File) {
    setRefusal(null);
    setFailure(null);
    setDownloaded(null);
    setUnsure(false);
    setFile(null);
    setResult(null);
    const tooLarge = localRefusal(picked.size);
    if (tooLarge) return setRefusal(tooLarge);
    try {
      setFile({ name: picked.name, content: await picked.arrayBuffer() });
    } catch {
      setRefusal({ code: 'UNREADABLE', columns: [] });
    }
  }

  async function upload() {
    if (!file) return;
    begin('upload');
    const outcome = await callApi(() => scheduleApi.importRoster(client, file.content));
    setBusy(null);
    if (outcome.ok) {
      setUnsure(false);
      setResult(outcome.data);
      if (outcome.data.drafted > 0) setTouched(true);
      return;
    }
    if (isUnsure(outcome.failure)) {
      // Sending the same file again replaces its own one-day drafts, so "upload again" is safe.
      setUnsure(true);
      setTouched(true);
    }
    refuse(outcome.failure);
  }

  async function download(what: 'template' | 'rejected') {
    if (what === 'rejected' && !file) return;
    begin(what);
    const outcome = await callApi<unknown>(() =>
      what === 'template' ? scheduleApi.rosterImportTemplate(client) : scheduleApi.rejectedRosterRows(client, file!.content),
    );
    setBusy(null);
    if (!outcome.ok) return refuse(outcome.failure);
    saveBlob(`roster-${what}.xlsx`, outcome.data as Blob);
    setDownloaded(what);
  }

  /** Back to choosing a file (a corrected one), keeping what the dialog already wrote. */
  function chooseAnother() {
    setFile(null);
    setResult(null);
    setRefusal(null);
    setFailure(null);
    setDownloaded(null);
    setUnsure(false);
  }

  return { file, result, busy, downloaded, refusal, failure, unsure, touched, choose, upload, download, chooseAnother };
}

export type RosterImport = ReturnType<typeof useRosterImport>;
