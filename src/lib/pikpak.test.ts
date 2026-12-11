import { afterEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  pikpakStatus: vi.fn(),
  pikpakLoginStart: vi.fn(),
  pikpakLoginPoll: vi.fn(),
  pikpakOpenPage: vi.fn(),
  pikpakAccount: vi.fn()
}));
vi.mock('./api', () => ({ api: mocks, toMsg: (error: unknown) => (error && typeof error === 'object' && 'key' in error ? error : { key: String(error), args: [] }) }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: vi.fn() }));
import { app } from './app.svelte';
import { pikpak, quotaPercent, quotaReset } from './pikpak.svelte';

describe('PikPak quota display', () => {
  it('shows a share only when both numbers are known', () => {
    expect(quotaPercent(256, 1024)).toBe(25);
    expect(quotaPercent(2048, 1024)).toBe(100);
    expect(quotaPercent(null, 1024)).toBeNull();
    expect(quotaPercent(1, 0)).toBeNull();
  });

  it('reads reset values as dates, Unix seconds or seconds from now', () => {
    const now = Date.UTC(2026, 11, 11);
    expect(quotaReset('2027-01-01T00:00:00Z')?.toISOString()).toBe('2027-01-01T00:00:00.000Z');
    expect(quotaReset('1798761600')?.toISOString()).toBe('2027-01-01T00:00:00.000Z');
    expect(quotaReset('3600', now)?.getTime()).toBe(now + 3_600_000);
    expect(quotaReset('soon')).toBeNull();
    expect(quotaReset(null)).toBeNull();
  });
});

describe('PikPak device sign-in', () => {
  afterEach(() => {
    vi.useRealTimers();
    pikpak.cancelSignIn();
  });

  it('opens the activation page and polls at the given interval until confirmed', async () => {
    vi.useFakeTimers();
    mocks.pikpakLoginStart.mockResolvedValue({ deviceCode: 'dc', userCode: 'AB12', verificationUri: 'https://mypikpak.com/drive/activate?user_code=AB12', expiresIn: 300, interval: 2 });
    mocks.pikpakOpenPage.mockResolvedValue(undefined);
    mocks.pikpakLoginPoll.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    mocks.pikpakStatus.mockResolvedValue({ cliPath: 'pikpak', version: 'v0.6.0', signedIn: true, hasToken: false, error: null });
    const done = pikpak.signIn();
    await vi.advanceTimersByTimeAsync(0);
    expect(pikpak.login?.userCode).toBe('AB12');
    expect(mocks.pikpakOpenPage).toHaveBeenCalledWith('https://mypikpak.com/drive/activate?user_code=AB12');
    await vi.advanceTimersByTimeAsync(4000);
    await done;
    expect(mocks.pikpakLoginPoll).toHaveBeenCalledTimes(2);
    expect(pikpak.login).toBeNull();
    expect(app.pikpakSignedIn).toBe(true);
  });

  it('stops polling when cancelled', async () => {
    vi.useFakeTimers();
    mocks.pikpakLoginPoll.mockReset().mockResolvedValue(false);
    mocks.pikpakLoginStart.mockResolvedValue({ deviceCode: 'dc', userCode: 'X', verificationUri: 'https://mypikpak.com/a', expiresIn: 300, interval: 2 });
    const done = pikpak.signIn();
    await vi.advanceTimersByTimeAsync(2000);
    pikpak.cancelSignIn();
    await vi.advanceTimersByTimeAsync(10_000);
    await done;
    expect(mocks.pikpakLoginPoll).toHaveBeenCalledTimes(1);
    expect(pikpak.login).toBeNull();
  });
});
