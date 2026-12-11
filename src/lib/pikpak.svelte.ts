import { api, toMsg } from './api';
import { app } from './app.svelte';
import type { DeviceLogin, Msg, PikPakAccount, PikPakStatus, PikPakTrashItem } from './types';

/** The command the official installer documents, shown when the CLI is not found. */
export const PIKPAK_INSTALL = {
  windows: 'irm https://download.mypikpak.com/cli/install.ps1 | iex',
  unix: 'curl -fsSL https://download.mypikpak.com/cli/install.sh | bash'
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** PikPak runs through its CLI: where it is, the device sign-in in progress and the account panel. */
class PikPakState {
  status = $state<PikPakStatus | null>(null);
  checking = $state(false);
  installing = $state(false);
  installError = $state<Msg | null>(null);
  login = $state<DeviceLogin | null>(null);
  loginError = $state<Msg | null>(null);
  account = $state.raw<PikPakAccount | null>(null);
  accountLoading = $state(false);
  accountError = $state<Msg | null>(null);
  trash = $state.raw<PikPakTrashItem[] | null>(null);
  trashLoading = $state(false);
  trashError = $state<Msg | null>(null);
  restoring = $state(false);
  private trashGeneration = 0;
  private loginGeneration = 0;
  private accountGeneration = 0;
  private accountUpdated = 0;

  /** One click: run PikPak's official installer, then look for the CLI again. */
  async install() {
    if (this.installing) return;
    this.installing = true;
    this.installError = null;
    try {
      await api.pikpakInstall();
      // A path chosen earlier that no longer exists would hide the freshly installed CLI.
      if (app.settings.pikpakCliPath && !this.status?.cliPath) await app.setSettings({ pikpakCliPath: '' });
      await this.refreshStatus();
      if (this.status?.cliPath) app.toast({ key: 'Đã cài PikPak CLI.', args: [] }, 'success');
      else this.installError = { key: 'Đã chạy trình cài nhưng chưa tìm thấy PikPak CLI. Thử khởi động lại app hoặc chọn file pikpak.', args: [] };
    } catch (error) {
      this.installError = toMsg(error);
    } finally {
      this.installing = false;
    }
  }

  async refreshStatus() {
    if (this.checking) return;
    this.checking = true;
    try {
      const status = await api.pikpakStatus();
      this.status = status;
      if (status.cliPath) this.installError = null;
      app.pikpakSignedIn = status.signedIn;
    } catch (error) {
      this.loginError = toMsg(error);
    } finally {
      this.checking = false;
    }
  }

  /** Device flow: show the code, open PikPak's page, then check about every `interval` seconds until confirmed. */
  async signIn() {
    const generation = ++this.loginGeneration;
    this.loginError = null;
    try {
      const login = await api.pikpakLoginStart();
      if (generation !== this.loginGeneration) return;
      this.login = login;
      void api.pikpakOpenPage(login.verificationUri).catch(() => {});
      const deadline = Date.now() + login.expiresIn * 1000;
      while (generation === this.loginGeneration && Date.now() < deadline) {
        await sleep(Math.max(1, login.interval) * 1000);
        if (generation !== this.loginGeneration) return;
        if (await api.pikpakLoginPoll(login.deviceCode)) {
          this.login = null;
          app.pikpakSignedIn = true;
          app.toast({ key: 'Đã đăng nhập PikPak.', args: [] }, 'success');
          await this.refreshStatus();
          void this.refreshAccount(true);
          return;
        }
      }
      if (generation === this.loginGeneration) {
        this.login = null;
        this.loginError = { key: 'Mã đăng nhập PikPak đã hết hạn. Bấm Đăng nhập để lấy mã mới.', args: [] };
      }
    } catch (error) {
      if (generation === this.loginGeneration) {
        this.login = null;
        this.loginError = toMsg(error);
      }
    }
  }

  cancelSignIn() {
    this.loginGeneration++;
    this.login = null;
  }

  async signOut() {
    this.cancelSignIn();
    await app.run(() => api.pikpakLogout());
    app.pikpakSignedIn = false;
    this.clearAccount();
    await this.refreshStatus();
  }

  async loadTrash() {
    const generation = ++this.trashGeneration;
    this.trashLoading = true;
    this.trashError = null;
    try {
      const items = await api.pikpakTrash();
      if (generation === this.trashGeneration) this.trash = items;
    } catch (error) {
      if (generation === this.trashGeneration) this.trashError = toMsg(error);
    } finally {
      if (generation === this.trashGeneration) this.trashLoading = false;
    }
  }

  /** PikPak only accepts the request here; the items leave the list now instead of waiting for it to finish. */
  async restore(ids: string[]): Promise<boolean> {
    if (this.restoring || ids.length === 0) return false;
    this.restoring = true;
    try {
      await api.pikpakRestore(ids);
      const gone = new Set(ids);
      this.trashGeneration++;
      this.trashLoading = false;
      this.trash = (this.trash ?? []).filter((item) => !gone.has(item.id));
      app.toast({ key: 'Đã gửi yêu cầu khôi phục {0} mục từ thùng rác PikPak.', args: [String(ids.length)] }, 'success');
      void this.refreshAccount(true);
      return true;
    } catch (error) {
      app.toast(toMsg(error), 'error');
      return false;
    } finally {
      this.restoring = false;
    }
  }

  clearTrash() {
    this.trashGeneration++;
    this.trash = null;
    this.trashError = null;
    this.trashLoading = false;
  }

  clearAccount() {
    this.accountGeneration++;
    this.account = null;
    this.accountError = null;
    this.accountLoading = false;
    this.accountUpdated = 0;
  }

  async refreshAccount(force = false) {
    if (!app.accounts.some((a) => a.provider === 'pikPak' && a.hasToken) || this.accountLoading) return;
    if (!force && this.account && Date.now() - this.accountUpdated < 60_000) return;
    const generation = ++this.accountGeneration;
    this.accountLoading = true;
    this.accountError = null;
    try {
      const details = await api.pikpakAccount();
      if (generation !== this.accountGeneration) return;
      this.account = details;
      this.accountUpdated = Date.now();
    } catch (error) {
      if (generation === this.accountGeneration) this.accountError = toMsg(error);
    } finally {
      if (generation === this.accountGeneration) this.accountLoading = false;
    }
  }
}

export const pikpak = new PikPakState();

/** Share of a quota in percent (0–100), or `null` when PikPak did not send both numbers. */
export function quotaPercent(used: number | null | undefined, limit: number | null | undefined): number | null {
  if (used == null || limit == null || limit <= 0) return null;
  return Math.min(100, Math.max(0, (used / limit) * 100));
}

/** A reset value from the quota headers: a date, Unix seconds, or seconds from now. */
export function quotaReset(value: string | null | undefined, now = Date.now()): Date | null {
  if (!value) return null;
  const text = value.trim();
  if (/^\d+$/.test(text)) {
    const number = Number(text);
    // Large numbers are Unix seconds; small ones count seconds until the reset.
    return new Date(number > 1_000_000_000 ? number * 1000 : now + number * 1000);
  }
  const date = new Date(text);
  return Number.isNaN(date.getTime()) ? null : date;
}
