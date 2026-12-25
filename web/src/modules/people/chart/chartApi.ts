import type { ApiClient, Schemas } from '@datropix/api-client';

/** The people chart along the reporting line (T-0263 S2): the generated client only. */
export type ChartLevel = Schemas['ChartLevel'];
export type ChartNode = Schemas['ChartNode'];
export type ChartPerson = Schemas['ChartPerson'];

export const chartApi = {
  /** The reader's top level: the people in his reach whose manager is not (or is no longer active). */
  top: (client: ApiClient, query: { limit: number; cursor?: string }) => client.GET('/v1/people/chart', { params: { query } }),
  /** One person's direct reports in reach, by employee code; 404 when he is out of reach, inactive or unknown. */
  reports: (client: ApiClient, employeeId: string, query: { limit: number; cursor?: string }) =>
    client.GET('/v1/people/chart/{employee_id}/reports', { params: { path: { employee_id: employeeId }, query } }),
  /** One person with the names of his managers above him (also beyond the reader's reach); 404 as `reports`. */
  person: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/people/chart/{employee_id}', { params: { path: { employee_id: employeeId } } }),
};
