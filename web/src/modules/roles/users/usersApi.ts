import type { ApiClient, Schemas } from '@datropix/api-client';
import { type CallOutcome, callApi } from '@/lib/apiResult';
import type { InviteView } from './usersModel';

const invite = (id: string) => ({ params: { path: { invite_id: id } } });
const member = (id: string) => ({ params: { path: { membership_id: id } } });

/** Every call of the users screen: the generated client only (contract T-0093 part 3). */
export const usersApi = {
  invitesPage: (client: ApiClient, cursor?: string) =>
    client.GET('/v1/access/invites', { params: { query: { limit: 200, ...(cursor ? { cursor } : {}) } } }),
  createInvite: (client: ApiClient, body: Schemas['InviteCreateInput']) => client.POST('/v1/access/invites', { body }),
  resendInvite: (client: ApiClient, id: string) => client.POST('/v1/access/invites/{invite_id}/resend', invite(id)),
  revokeInvite: (client: ApiClient, id: string) => client.POST('/v1/access/invites/{invite_id}/revoke', invite(id)),
  deactivate: (client: ApiClient, membershipId: string) =>
    client.POST('/v1/access/users/{membership_id}/deactivate', member(membershipId)),
  reactivate: (client: ApiClient, membershipId: string) =>
    client.POST('/v1/access/users/{membership_id}/reactivate', member(membershipId)),
};

/** Most pages the invitations list follows (200 per page → 2 000 invitations, newest first). */
const MAX_INVITE_PAGES = 10;

/** The company's invitations, newest first (cursor-paged on the server). */
export async function loadInvites(client: ApiClient): Promise<CallOutcome<InviteView[]>> {
  const items: InviteView[] = [];
  let cursor: string | undefined;
  for (let page = 0; page < MAX_INVITE_PAGES; page += 1) {
    const outcome = await callApi(() => usersApi.invitesPage(client, cursor));
    if (!outcome.ok) return outcome;
    items.push(...outcome.data.items);
    if (!outcome.data.page.next_cursor) break;
    cursor = outcome.data.page.next_cursor;
  }
  return { ok: true, data: items };
}
