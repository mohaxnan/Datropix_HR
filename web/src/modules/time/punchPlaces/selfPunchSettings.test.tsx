import { screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { setting } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { SettingsSectionPage } from '@/modules/settings/SettingsSectionPage';
import { sectionBySlug } from '@/modules/settings/settingsSections';

/** The self check-in company settings in the settings list (T-0242 W1 parts waiting for S2 / S3 / S4). */
const SETTINGS = [
  setting('time.self_punch.enabled', 'ATTENDANCE', 'BOOLEAN', false),
  setting('time.self_punch.max_accuracy_m', 'ATTENDANCE', 'INTEGER', 100),
  setting('time.punch.position.retention_days', 'ATTENDANCE', 'INTEGER', 180),
  setting('time.device_binding.mode', 'ATTENDANCE', 'STRING', 'OFF'),
  setting('privacy.contact', 'GENERAL', 'STRING', ''),
  setting('privacy.dpo_contact', 'GENERAL', 'STRING', ''),
];

function page(slug: 'attendance' | 'general', patch = () => jsonResponse(200, { settings: SETTINGS })) {
  const def = sectionBySlug(slug)!;
  const { client, requests } = fakeApi({
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: SETTINGS }),
    'PATCH /v1/tenancy/settings': patch,
  });
  return { requests, ...renderScreen(<SettingsSectionPage def={def} />, { client, locale: 'en' }) };
}

describe('self check-in settings (T-0242)', () => {
  it('attendance: on/off, accuracy, retention and the binding mode with their words', async () => {
    page('attendance');
    expect(await screen.findByText('Employees check in themselves')).toBeInTheDocument();
    expect(screen.getByLabelText('Largest accepted location error (m)')).toHaveValue('100');
    const retention = screen.getByLabelText('How long coordinates outside the fence are kept (days)');
    expect(retention).toHaveAccessibleDescription(/not raise it above 180/);
    expect(screen.getByRole('radio', { name: 'Block punches from an unlinked phone' })).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'No binding' })).toBeChecked();
  });

  it('general: the privacy contacts that fill the notice', async () => {
    page('general');
    expect(await screen.findByLabelText('Privacy contact')).toHaveAccessibleDescription(/privacy notice/);
    expect(screen.getByLabelText('Data protection officer (optional)')).toBeInTheDocument();
  });

  it('retention 181 refused by the server: a field error with the bounds, the value kept', async () => {
    const { user } = page('attendance', () => errorResponse(400, 'VALIDATION_FAILED', [{ field: 'changes[0].value', code: 'OUT_OF_RANGE' }]));
    const retention = await screen.findByLabelText('How long coordinates outside the fence are kept (days)');
    await user.clear(retention);
    await user.type(retention, '181');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await user.click(await screen.findByRole('button', { name: 'Save 1 change' }));
    await waitFor(() => expect(retention).toHaveAttribute('aria-invalid', 'true'));
    expect(retention).toHaveAccessibleDescription(/30 to 180 days\./);
    expect(retention).toHaveValue('181');
  });
});
