<script lang="ts">
  import { untrack } from 'svelte';
  import ArrowClockwise from 'phosphor-svelte/lib/ArrowClockwise';
  import { api } from '../api';
  import { app } from '../app.svelte';
  import { formatBytes } from '../browser';
  import { languageTag } from '../languages';
  import { t, tm } from '../i18n.svelte';
  import { pikpak, quotaPercent, quotaReset } from '../pikpak.svelte';

  let { compact = false }: { compact?: boolean } = $props();

  const connected = $derived(app.accounts.find((account) => account.provider === 'pikPak')?.hasToken ?? false);
  const identity = $derived(app.accounts.find((account) => account.provider === 'pikPak')?.user?.username ?? '');
  const details = $derived(pikpak.account);
  const locale = $derived(languageTag(app.settings.language));
  const bytes = (value: number | null | undefined) => value == null ? '—' : formatBytes(value);
  const date = (value: string | Date | null | undefined) => {
    if (!value) return '—';
    const parsed = value instanceof Date ? value : new Date(value);
    return Number.isNaN(parsed.getTime()) ? String(value) : parsed.toLocaleDateString(locale);
  };
  const storage = $derived(quotaPercent(details?.storageUsedBytes, details?.storageLimitBytes));

  /** PikPak's three traffic dimensions; unknown header names are shown as sent. */
  function dimensionLabel(dimension: string) {
    const key = dimension.toLowerCase().replace(/[^a-z]/g, '');
    if (['offline', 'clouddownload', 'cloud', 'task', 'tasks'].includes(key)) return t('Cloud Download');
    if (['downstream', 'download', 'down', 'play', 'traffic'].includes(key)) return t('Downstream (tải về, xem, preview)');
    if (['upload', 'upstream', 'up'].includes(key)) return t('Upload');
    return dimension;
  }
  function limitLabel(key: string) {
    return ({ upload_flow: t('Lưu lượng upload'), space_size: t('Dung lượng'), decompress_limit: t('Giới hạn giải nén'), trash_duration: t('Giữ trong thùng rác (ngày)') } as Record<string, string>)[key] ?? key;
  }

  $effect(() => {
    connected; identity;
    untrack(() => {
      if (connected) void pikpak.refreshAccount();
      else pikpak.clearAccount();
    });
  });
</script>

{#if connected}
  <section class="card pikpak-account" aria-label={t('Tài khoản PikPak')}>
    <header>
      <div class="identity"><b>PikPak{#if details}<span class="pill info">{details.plan}</span>{/if}</b><span class="caption ell" title={details?.email ?? details?.account ?? identity}>{details?.email ?? details?.account ?? identity}</span></div>
      <button class="btn icon" disabled={pikpak.accountLoading} onclick={() => pikpak.refreshAccount(true)} title={t('Làm mới tài khoản')} aria-label={t('Làm mới tài khoản')}><ArrowClockwise size={16} weight="bold" /></button>
    </header>
    {#if pikpak.accountLoading && !details}<p class="caption">{t('Đang tải thông tin tài khoản…')}</p>{/if}
    {#if pikpak.accountError}<p class="error" role="alert">{tm(pikpak.accountError)}</p>{/if}
    {#if details}
      <div class="metrics" class:compact>
        <div><span class="caption">{t('Hết hạn gói')}</span><b>{date(details.expiresAt)}</b></div>
        <div><span class="caption">{t('Dung lượng đã dùng / tổng')}</span><b>{bytes(details.storageUsedBytes)} / {details.storageUnlimited ? t('Không giới hạn') : bytes(details.storageLimitBytes)}</b></div>
        <div><span class="caption">{t('Trong thùng rác')}</span><b>{bytes(details.storageTrashBytes)}</b></div>
        {#each details.limits as limit (limit.key)}
          <div><span class="caption">{limitLabel(limit.key)}</span><b>{limit.used ? `${limit.used} / ` : ''}{limit.limit ?? '—'}</b></div>
        {/each}
      </div>
      {#if storage != null && !details.storageUnlimited}
        <div class="usage" role="progressbar" aria-label={t('Dung lượng đã dùng / tổng')} aria-valuenow={storage} aria-valuemin="0" aria-valuemax="100"><span style:width="{storage}%"></span></div>
      {/if}

      <h3>{t('Hạn mức Connected Apps tháng này')}</h3>
      {#if details.quotas.length}
        <div class="quotas">
          {#each details.quotas as quota (quota.dimension)}
            {@const percent = quotaPercent(quota.usedBytes, quota.limitBytes)}
            {@const reset = quotaReset(quota.reset)}
            <div class="quota">
              <div class="line"><b>{dimensionLabel(quota.dimension)}</b><span>{bytes(quota.usedBytes)} / {bytes(quota.limitBytes)}{#if percent != null} · {Math.round(percent)}%{/if}</span></div>
              {#if percent != null}
                <div class="usage" class:full={percent >= 100} class:high={percent >= 80 && percent < 100} role="progressbar" aria-label={dimensionLabel(quota.dimension)} aria-valuenow={percent} aria-valuemin="0" aria-valuemax="100"><span style:width="{percent}%"></span></div>
              {/if}
              {#if quota.reset}<span class="caption">{t('Đặt lại: {0}', reset ? reset.toLocaleString(locale) : quota.reset)}</span>{/if}
            </div>
          {/each}
        </div>
      {:else}
        <p class="caption">{t('PikPak chưa gửi số liệu hạn mức Connected Apps cho lần đọc này. Xem mức đã dùng ở Account & Security → Connected Apps trên web PikPak.')}</p>
      {/if}
      <p class="caption">{t('Connected Apps (gồm DebridDock) dùng chung tối đa 25% Transfer Quota mỗi tháng cho từng loại: Cloud Download, Downstream và Upload. Tài khoản Free còn giới hạn 5 GB tải về mỗi ngày. Khi chạm giới hạn, tải về chậm còn khoảng 100 KB/s, upload và Cloud Download mới bị chặn.')}</p>
      <button class="btn link" onclick={() => api.openTokenPage('pikPak')}>{t('Mở Connected Apps trên PikPak')}</button>
      {#if details.warning}<p class="error" role="alert">{tm(details.warning)}</p>{/if}
    {/if}
  </section>
{/if}

<style>
  .pikpak-account { padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; flex: none; min-width: 0; }
  header { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  h3 { margin: 4px 0 0; font-size: 13px; font-weight: 600; }
  .identity { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .identity b { display: flex; align-items: center; gap: 8px; }
  .ell { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .metrics { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .metrics.compact { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .metrics > div { display: flex; flex-direction: column; gap: 5px; min-width: 0; }
  .metrics b { font-size: 13px; font-variant-numeric: tabular-nums; }
  .quotas { display: flex; flex-direction: column; gap: 10px; }
  .quota { display: flex; flex-direction: column; gap: 5px; }
  .line { display: flex; justify-content: space-between; gap: 12px; font-size: 13px; font-variant-numeric: tabular-nums; }
  .usage { height: 4px; border-radius: 999px; background: var(--track); overflow: hidden; }
  .usage span { display: block; height: 100%; background: var(--accent); }
  .usage.high span { background: var(--partial); }
  .usage.full span { background: var(--danger); }
  .error { color: var(--danger); font-size: 12px; line-height: 1.5; }
  .btn.link { align-self: flex-start; }
  @media (max-width: 1050px) { .metrics { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
</style>
