import type { ApiClient, Schemas } from '@datropix/api-client';

export type Notification = Schemas['Notification'];
export type NotificationPage = Schemas['NotificationPage'];
export type NotificationKind = Schemas['NotificationKind'];
export type NotificationEntityType = Schemas['NotificationEntityType'];
export type NotificationParams = Schemas['NotificationParams'];
export type AlertSettings = Schemas['AlertSettings'];

/** The page size of `/notifications`; the bell dropdown shows the first few of a smaller page. */
export const NOTIFICATIONS_PAGE_SIZE = 25;
export const DROPDOWN_SIZE = 6;

type Result<T> = { data?: T; error?: unknown; response: Response };

/** A 204 has no body: success is the status alone (reported as `data: true` for `callApi`). */
async function noContent(call: Promise<{ error?: unknown; response: Response }>): Promise<Result<true>> {
  const result = await call;
  return result.response.ok ? { data: true, response: result.response } : { error: result.error, response: result.response };
}

/** Every notifications call (`/v1/me/notifications/*`, `/v1/alerts/settings`, T-0130), through the generated client. */
export const notificationsApi = {
  list: (client: ApiClient, { unreadOnly = false, limit = NOTIFICATIONS_PAGE_SIZE, cursor }: { unreadOnly?: boolean; limit?: number; cursor?: string } = {}) =>
    client.GET('/v1/me/notifications', {
      params: { query: { limit, ...(unreadOnly ? { unread_only: true } : {}), ...(cursor ? { cursor } : {}) } },
    }),
  unreadCount: (client: ApiClient) => client.GET('/v1/me/notifications/unread-count'),
  markRead: (client: ApiClient, id: string) =>
    noContent(client.POST('/v1/me/notifications/{notification_id}/read', { params: { path: { notification_id: id } } })),
  markAllRead: (client: ApiClient) => noContent(client.POST('/v1/me/notifications/read-all')),
  getSettings: (client: ApiClient) => client.GET('/v1/alerts/settings'),
  updateSettings: (client: ApiClient, body: AlertSettings) => client.PUT('/v1/alerts/settings', { body }),
};

/**
 * Screens that change read state tell the bell to refresh its count at once (instead of waiting for
 * the next poll). A window event keeps the bell (app shell) and the lazy pages decoupled.
 */
export const NOTIFICATIONS_CHANGED_EVENT = 'datropix:notifications-changed';

export function announceNotificationsChanged(): void {
  window.dispatchEvent(new Event(NOTIFICATIONS_CHANGED_EVENT));
}
