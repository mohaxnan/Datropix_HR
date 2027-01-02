import type { ApiClient } from '@datropix/api-client';
import { type DependencyList, useCallback, useEffect, useRef, useState } from 'react';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { type BoardQuery, SHEET_PAGE_SIZE, sheetApi } from '../sheetApi';
import type { SheetBoard, SheetBoardIssue, SheetKey } from '../sheetTypes';
import { BOARD_MAX } from './boardModel';

export type BoardState =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; board: Omit<SheetBoard, 'items' | 'page'>; rows: SheetBoardIssue[]; cursor: string | null };

/**
 * The board's pages: the first one brings the counts and whether the sheet is confirmed. `refresh` reads the rows
 * again in place (as many as are shown) without going blank; new `deps` start over with the loading state.
 */
export function useBoard(client: ApiClient, { entity, month, group }: SheetKey, query: BoardQuery, deps: DependencyList) {
  const [state, setState] = useState<BoardState>({ status: 'loading' });
  const [more, setMore] = useState<{ busy: boolean; failure: ApiFailure | null }>({ busy: false, failure: null });
  const queryRef = useRef(query);
  const stateRef = useRef(state);
  /** Answers of an older run are dropped. */
  const run = useRef(0);
  useEffect(() => {
    queryRef.current = query;
    stateRef.current = state;
  });

  const read = useCallback(
    async (limit: number, quiet: boolean) => {
      run.current += 1;
      const mine = run.current;
      if (!quiet) setState({ status: 'loading' });
      setMore({ busy: false, failure: null });
      const outcome = await callApi(() => sheetApi.board(client, { entity, month, group }, { ...queryRef.current, limit }));
      if (mine !== run.current) return;
      if (!outcome.ok) {
        if (!quiet || stateRef.current.status !== 'ready') setState({ status: 'failed', failure: outcome.failure });
        return;
      }
      const { items, page, ...board } = outcome.data;
      setState({ status: 'ready', board, rows: items, cursor: page.has_more ? (page.next_cursor ?? null) : null });
    },
    [client, entity, month, group],
  );

  useEffect(() => {
    void read(SHEET_PAGE_SIZE, false);
    return () => {
      run.current += 1;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the caller lists the inputs of the query
  }, [...deps, read]);

  const refresh = useCallback(() => {
    const now = stateRef.current;
    const shown = now.status === 'ready' ? now.rows.length : 0;
    return read(Math.min(Math.max(shown, SHEET_PAGE_SIZE), BOARD_MAX), true);
  }, [read]);

  const loadMore = useCallback(async () => {
    const now = stateRef.current;
    if (now.status !== 'ready' || !now.cursor) return;
    const mine = run.current;
    setMore({ busy: true, failure: null });
    const outcome = await callApi(() => sheetApi.board(client, { entity, month, group }, { ...queryRef.current, limit: SHEET_PAGE_SIZE, cursor: now.cursor ?? undefined }));
    if (mine !== run.current) return;
    if (!outcome.ok) {
      setMore({ busy: false, failure: outcome.failure });
      return;
    }
    setMore({ busy: false, failure: null });
    const { items, page } = outcome.data;
    setState((prev) =>
      prev.status === 'ready' ? { ...prev, rows: [...prev.rows, ...items], cursor: page.has_more ? (page.next_cursor ?? null) : null } : prev,
    );
  }, [client, entity, month, group]);

  return { state, more, refresh, loadMore, reload: () => void read(SHEET_PAGE_SIZE, false) };
}
