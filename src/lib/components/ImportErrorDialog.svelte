<script lang="ts">
  import WarningCircle from 'phosphor-svelte/lib/WarningCircle';
  import { t, tm } from '../i18n.svelte';
  import { languageTag, type Language } from '../languages';
  import { remoteStatus } from '../remote';
  import { providerLabel, type Draft } from '../types';

  let { draft, cloudStatus, paused, language, onclose }: {
    draft: Draft;
    cloudStatus: string | undefined;
    paused: boolean;
    language: Language;
    onclose: () => void;
  } = $props();

  let modal: HTMLDialogElement | undefined = $state();
  const stepLabels = {
    verifyAccount: 'Kiểm tra tài khoản',
    addTorrent: 'Thêm torrent vào dịch vụ',
    checkQueue: 'Kiểm tra hàng chờ của dịch vụ',
    readFiles: 'Đọc danh sách file',
  };
  const failure = $derived(draft.inspectionFailure);
  const reason = $derived(draft.inspectionError ? tm(draft.inspectionError) : cloudStatus ? tm(remoteStatus(cloudStatus, 0).label) : t('Lỗi import'));
  const retryAt = $derived(!paused && draft.nextInspectionAt
    ? new Date(draft.nextInspectionAt).toLocaleString(languageTag(language), { dateStyle: 'short', timeStyle: 'short' })
    : null);

  $effect(() => {
    const element = modal;
    if (element && !element.open) {
      element.showModal();
      return () => element.close();
    }
  });
</script>

<dialog bind:this={modal} class="import-error card" aria-labelledby="import-error-title" aria-describedby="import-error-reason" {onclose}>
  <header>
    <span class="warning-icon" aria-hidden="true"><WarningCircle size={23} weight="duotone" /></span>
    <div>
      <h2 id="import-error-title" class="section">{t('Chi tiết lỗi import')}</h2>
      <p class="caption">{draft.name} · {providerLabel(draft.provider)}</p>
    </div>
  </header>
  <p id="import-error-reason">{reason}</p>
  {#if failure || cloudStatus || retryAt}
    <dl>
      {#if failure}
        <dt>{t('Bước bị lỗi')}</dt><dd>{t(stepLabels[failure.step])}</dd>
        {#if failure.status !== null}<dt>HTTP</dt><dd>{failure.status}</dd>{/if}
        {#if failure.code}<dt>{t('Mã lỗi')}</dt><dd>{failure.code}</dd>{/if}
      {/if}
      {#if cloudStatus}<dt>{t('Trạng thái')}</dt><dd>{cloudStatus}</dd>{/if}
      {#if retryAt}<dt>{t('Lần thử lại tiếp theo')}</dt><dd>{retryAt}</dd>{/if}
    </dl>
  {/if}
  <form method="dialog">
    <button class="btn outline" type="submit">{t('Đóng')}</button>
  </form>
</dialog>

<style>
  .import-error { width: min(500px, calc(100vw - 32px)); max-height: calc(100dvh - 48px); border: 0; border-radius: 24px; padding: 22px; background: var(--glass-strong); color: var(--ink); box-shadow: var(--float); overflow-y: auto; }
  .import-error[open] { display: flex; flex-direction: column; gap: 14px; }
  .import-error::backdrop { background: rgb(10 10 11 / 0.36); backdrop-filter: blur(4px); }
  header { display: flex; align-items: flex-start; gap: 12px; }
  header > div { min-width: 0; }
  .warning-icon { flex: none; display: grid; place-items: center; width: 42px; height: 42px; border-radius: 14px; background: var(--danger-soft); color: var(--danger); }
  p, dd { overflow-wrap: anywhere; user-select: text; }
  #import-error-reason { white-space: pre-wrap; line-height: 1.5; }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 6px 14px; margin: 0; padding: 12px; border-radius: 12px; background: var(--subtle); }
  dt { color: var(--muted); }
  dd { margin: 0; }
  form { display: flex; justify-content: flex-end; }
</style>
