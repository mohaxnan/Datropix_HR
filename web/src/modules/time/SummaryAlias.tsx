import { useEffect } from 'react';
import { navigate } from '@/app/router';
import { LoadingState } from '@/components/states';
import { TIME_PATHS, readSheetQuery } from './paths';

/** `/time/summary?month=` (the old monthly summary) → the monthly attendance sheet (T-0149). */
export function SummaryAlias() {
  useEffect(() => navigate(TIME_PATHS.sheet(null, readSheetQuery(window.location.search).month), { replace: true }), []);
  return <LoadingState />;
}
