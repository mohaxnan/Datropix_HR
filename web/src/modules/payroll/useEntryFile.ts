import type { Schemas } from '@datropix/api-client';
import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { saveBlob } from '@/modules/letters/lettersModel';
import { payrollApi } from './payrollApi';
import type { PayrollRun } from './payrollTypes';

export type EntryFileCheck = Schemas['EntryFileCheck'];
export type EntryFileRow = Schemas['EntryFileRow'];
type EntryFileSaved = Schemas['EntryFileSaved'];

/** Limits of the server (`entry_import`): a larger file is refused here before it is sent. */
export const MAX_ENTRY_FILE = 2 * 1024 * 1024;
export const MAX_ENTRY_ROWS = 1000;

/** Why the file is not taken as a whole; `columns` = the fields it is about. */
export interface FileRefusal {
  code: string;
  columns: string[];
}

interface ChosenFile {
  name: string;
  /**
   * The content as it was when the file was chosen. Corrected in Excel afterwards, the file on the
   * disk is another one: the rows that were shown are the rows that are saved.
   */
  content: ArrayBuffer;
}

type Busy = 'template' | 'check' | 'save' | 'refused';

const has = (failure: ApiFailure, field: string, ...codes: string[]) =>
  failure.details.some((detail) => detail.field === field && codes.includes(detail.code));
/** No answer, or an answer that does not say whether the save went through. */
const isUnsure = (failure: ApiFailure) => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);

/** The entries of a run from one Excel file: the same file is sent to check it, to save it and for its refused rows (T-0170). */
export function useEntryFile(run: PayrollRun) {
  const client = useApiClient();
  const [file, setFile] = useState<ChosenFile | null>(null);
  const [check, setCheck] = useState<EntryFileCheck | null>(null);
  const [saved, setSaved] = useState<EntryFileSaved | null>(null);
  const [busy, setBusy] = useState<Busy | null>(null);
  const [downloaded, setDownloaded] = useState<'template' | 'refused' | null>(null);
  const [refusal, setRefusal] = useState<FileRefusal | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The rows changed between the check and the save, so they are shown again; `changedUnsure` = an earlier save got no answer. */
  const [changed, setChanged] = useState<false | 'changed' | 'changedUnsure'>(false);
  /** A save got no answer: it may have gone through. */
  const [unsure, setUnsure] = useState(false);
  /** The same, kept until the dialog closes: the page must read the items again. */
  const [doubt, setDoubt] = useState(false);
  const [closed, setClosed] = useState(false);
  /** Saved over all files of this dialog: a corrected file comes after the first one. */
  const [total, setTotal] = useState(0);

  function begin(next: Busy) {
    setBusy(next);
    setDownloaded(null);
    setRefusal(null);
    setFailure(null);
    setChanged(false);
  }

  function refuse(found: ApiFailure) {
    const ofFile = found.details.find((detail) => detail.field === 'file');
    if (has(found, 'status', 'RUN_NOT_OPEN')) setClosed(true);
    else if (ofFile) {
      setRefusal({ code: ofFile.code, columns: found.details.filter((detail) => detail.field !== 'file').map((detail) => detail.field) });
    } else setFailure(found);
  }

  async function runCheck(chosen: ChosenFile) {
    const outcome = await callApi(() => payrollApi.checkEntryFile(client, run.id, chosen.content));
    setBusy(null);
    if (outcome.ok) setCheck(outcome.data);
    else refuse(outcome.failure);
    return outcome.ok;
  }

  async function choose(picked: File) {
    begin('check');
    setCheck(null);
    setSaved(null);
    setFile(null);
    setUnsure(false);
    // Any file can be dropped; one that is no workbook is not sent at all.
    if (!/\.xlsx$/i.test(picked.name)) {
      setBusy(null);
      return setRefusal({ code: 'NOT_XLSX', columns: [] });
    }
    if (picked.size > MAX_ENTRY_FILE) {
      setBusy(null);
      return setRefusal({ code: 'TOO_LARGE', columns: [] });
    }
    let content: ArrayBuffer;
    try {
      content = await picked.arrayBuffer();
    } catch {
      setBusy(null);
      return setRefusal({ code: 'UNREADABLE', columns: [] });
    }
    const chosen = { name: picked.name, content };
    setFile(chosen);
    await runCheck(chosen);
  }

  /** Several files at once: none is taken, so that nobody thinks all of them were (q974-12). */
  function refuseMany() {
    begin('check');
    setBusy(null);
    setRefusal({ code: 'ONE_FILE', columns: [] });
  }

  /** Checks the same file again, after a check that got no answer. */
  async function again() {
    if (!file) return;
    begin('check');
    await runCheck(file);
  }

  async function save() {
    if (!file || !check?.check) return;
    const shown = check.check;
    begin('save');
    const outcome = await callApi(() => payrollApi.saveEntryFile(client, run.id, shown, file.content));
    if (outcome.ok) {
      setBusy(null);
      setUnsure(false);
      setTotal((prev) => prev + outcome.data.saved);
      return setSaved(outcome.data);
    }
    if (has(outcome.failure, 'check', 'CHANGED') || has(outcome.failure, 'file', 'NOTHING_TO_SAVE')) {
      setUnsure(false);
      if (await runCheck(file)) setChanged(unsure ? 'changedUnsure' : 'changed');
      return;
    }
    setBusy(null);
    if (isUnsure(outcome.failure)) {
      setUnsure(true);
      setDoubt(true);
    } else refuse(outcome.failure);
  }

  async function download(what: 'template' | 'refused') {
    if (what === 'refused' && !file) return;
    begin(what);
    const outcome = await callApi<unknown>(() =>
      what === 'template' ? payrollApi.entryFileTemplate(client, run.id) : payrollApi.refusedEntryRows(client, run.id, file!.content),
    );
    setBusy(null);
    if (!outcome.ok) return refuse(outcome.failure);
    saveBlob(`payroll-items-${run.month}-${what}.xlsx`, outcome.data as Blob);
    setDownloaded(what);
  }

  return { file, check, saved, busy, downloaded, refusal, failure, changed, unsure, doubt, closed, total, choose, refuseMany, again, save, download };
}

export type EntryFile = ReturnType<typeof useEntryFile>;
