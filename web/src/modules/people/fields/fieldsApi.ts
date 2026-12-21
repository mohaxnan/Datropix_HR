import type { ApiClient } from '@datropix/api-client';
import { forgetFieldDefinitions } from './fieldDefinitions';
import type { CustomFieldInput, CustomFieldUpdate, CustomFieldValuesInput } from './fieldsModel';

/** After a definition changed, the cached list (`fieldDefinitions`) is read anew by its next reader. */
function forgetting<T>(client: ApiClient, call: Promise<T>): Promise<T> {
  return call.finally(() => forgetFieldDefinitions(client));
}

/** Every call of the company's own employee fields (T-0238), through the generated client only. */
export const fieldsApi = {
  /** The settings page reads fresh (archived ones too); the list and the add-employee form read `useFieldDefinitions` (cached). */
  list: (client: ApiClient, includeArchived = false) =>
    client.GET('/v1/people/custom-fields', { params: { query: includeArchived ? { include_archived: true } : {} } }),
  create: (client: ApiClient, body: CustomFieldInput) => forgetting(client, client.POST('/v1/people/custom-fields', { body })),
  update: (client: ApiClient, id: string, body: CustomFieldUpdate) =>
    forgetting(client, client.PUT('/v1/people/custom-fields/{field_id}', { params: { path: { field_id: id } }, body })),
  /** DELETED when nobody held a value, ARCHIVED otherwise. */
  remove: (client: ApiClient, id: string, expectedVersion: number) =>
    forgetting(
      client,
      client.DELETE('/v1/people/custom-fields/{field_id}', {
        params: { path: { field_id: id }, query: { expected_version: expectedVersion } },
      }),
    ),
  restore: (client: ApiClient, id: string, expectedVersion: number) =>
    forgetting(
      client,
      client.POST('/v1/people/custom-fields/{field_id}/restore', {
        params: { path: { field_id: id }, query: { expected_version: expectedVersion } },
      }),
    ),
  /** Opening PERSONAL values is written to the audit log: called only when the person opens the part. */
  ofEmployee: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/people/employees/{employee_id}/custom-fields', { params: { path: { employee_id: employeeId } } }),
  saveValues: (client: ApiClient, employeeId: string, body: CustomFieldValuesInput) =>
    client.PUT('/v1/people/employees/{employee_id}/custom-fields', { params: { path: { employee_id: employeeId } }, body }),
};
