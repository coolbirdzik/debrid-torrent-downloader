<script lang="ts">
  import { onMount } from 'svelte';
  import { open as pickFile } from '@tauri-apps/plugin-dialog';
  import ArrowClockwise from 'phosphor-svelte/lib/ArrowClockwise';
  import Copy from 'phosphor-svelte/lib/Copy';
  import DownloadSimple from 'phosphor-svelte/lib/DownloadSimple';
  import FolderSimple from 'phosphor-svelte/lib/FolderSimple';
  import SignIn from 'phosphor-svelte/lib/SignIn';
  import SignOut from 'phosphor-svelte/lib/SignOut';
  import { api } from '../api';
  import { app } from '../app.svelte';
  import { copyText } from '../clipboard';
  import { t, tm } from '../i18n.svelte';
  import { PIKPAK_INSTALL, pikpak } from '../pikpak.svelte';

  const windows = typeof navigator !== 'undefined' && /windows/i.test(navigator.userAgent);
  const install = windows ? PIKPAK_INSTALL.windows : PIKPAK_INSTALL.unix;
  let cliPath = $state(app.settings.pikpakCliPath);
  $effect(() => { cliPath = app.settings.pikpakCliPath; });
  const status = $derived(pikpak.status);
  const found = $derived(!!status?.cliPath);

  onMount(() => { void pikpak.refreshStatus(); });

  async function savePath(value: string) {
    await app.setSettings({ pikpakCliPath: value.trim() });
    await pikpak.refreshStatus();
  }

  async function browse() {
    const picked = await pickFile({ multiple: false, directory: false, title: t('Chọn file PikPak CLI'), filters: windows ? [{ name: 'pikpak', extensions: ['exe'] }] : undefined });
    if (typeof picked === 'string') await savePath(picked);
  }

  const copy = (text: string) => copyText(text, { key: 'Đã sao chép lệnh cài đặt.', args: [] });
</script>

<div class="pikpak">
  <div class="between">
    <b>PikPak CLI</b>
    <button class="btn icon" disabled={pikpak.checking || pikpak.installing} onclick={() => pikpak.refreshStatus()} title={t('Kiểm tra lại')} aria-label={t('Kiểm tra lại')}><ArrowClockwise size={16} weight="bold" /></button>
  </div>
  {#if status && !found}
    <div class="between">
      <span class="caption">{t('Chưa tìm thấy PikPak CLI trên máy.')}</span>
      <button class="btn primary" disabled={pikpak.installing} onclick={() => pikpak.install()}>
        {#if pikpak.installing}<span class="spin"><ArrowClockwise size={16} weight="bold" /></span>{t('Đang cài…')}{:else}<DownloadSimple size={16} weight="bold" />{t('Cài PikPak CLI')}{/if}
      </button>
    </div>
    <p class="caption">{t('Hoặc tự chạy lệnh chính thức này trong terminal, rồi bấm Kiểm tra lại:')}</p>
    <div class="pair">
      <code class="ell" title={install}>{install}</code>
      <button class="btn outline icon" onclick={() => copy(install)} title={t('Sao chép')} aria-label={t('Sao chép')}><Copy size={16} /></button>
    </div>
  {:else if status}
    <p class="caption ell" title={status.cliPath ?? ''}>{status.version ? `${status.version} · ` : ''}{status.cliPath}</p>
  {/if}
  <div class="pair">
    <input type="text" bind:value={cliPath} placeholder={t('Tự tìm (PATH hoặc thư mục cài đặt)')} aria-label={t('Đường dẫn PikPak CLI')} spellcheck="false" onchange={() => savePath(cliPath)} />
    <button class="btn outline icon" onclick={browse} title={t('Chọn file')} aria-label={t('Chọn file')}><span class="ic amber"><FolderSimple size={17} weight="duotone" /></span></button>
  </div>
  {#if pikpak.installError}<p class="error" role="alert">{tm(pikpak.installError)}</p>{/if}
  {#if status?.error}<p class="error" role="alert">{tm(status.error)}</p>{/if}

  <div class="between">
    <span class="caption">{status?.signedIn ? t('Đã đăng nhập qua PikPak CLI (Connected App: DebridDock).') : t('Chưa đăng nhập PikPak.')}</span>
    {#if status?.signedIn}
      <button class="btn outline" onclick={() => pikpak.signOut()}><SignOut size={16} />{t('Đăng xuất')}</button>
    {:else}
      <button class="btn outline" disabled={!found || !!pikpak.login} onclick={() => pikpak.signIn()}><SignIn size={16} />{t('Đăng nhập PikPak')}</button>
    {/if}
  </div>
  {#if pikpak.login}
    <div class="device" role="status">
      <p>{t('Xác nhận trên trang PikPak vừa mở, kiểm tra mã bên dưới rồi đồng ý cấp quyền. App tự nhận khi xong.')}</p>
      <div class="code"><b>{pikpak.login.userCode}</b>
        <button class="btn link" onclick={() => api.pikpakOpenPage(pikpak.login!.verificationUri)}>{t('Mở lại trang xác nhận')}</button>
        <button class="btn link" onclick={() => pikpak.cancelSignIn()}>{t('Hủy')}</button>
      </div>
    </div>
  {/if}
  {#if pikpak.loginError}<p class="error" role="alert">{tm(pikpak.loginError)}</p>{/if}
  <p class="caption">{t('Hoặc dán Personal Access Token (tạo ở Account & Security → Connected Apps, chọn quyền đọc/quản lý file và Cloud Download) vào ô token bên dưới.')}</p>
</div>

<style>
  .pikpak { display: flex; flex-direction: column; gap: 8px; padding: 12px; border: 1px solid var(--stroke); border-radius: var(--radius-sm); }
  .between { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .pair { display: flex; gap: 8px; align-items: center; min-width: 0; }
  .pair input { flex: 1; min-width: 0; }
  code { flex: 1; min-width: 0; font-size: 12px; padding: 6px 8px; border-radius: 6px; background: var(--subtle); font-family: var(--mono); user-select: all; }
  .ell { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .device { display: flex; flex-direction: column; gap: 6px; padding: 10px; border-radius: 8px; background: var(--accent-soft); font-size: 13px; }
  .code { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .code b { font-size: 18px; letter-spacing: 2px; font-variant-numeric: tabular-nums; }
  .error { color: var(--danger); font-size: 12px; line-height: 1.5; }
  .between .btn { flex-shrink: 0; }
  .spin { display: inline-flex; animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
