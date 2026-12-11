<script lang="ts">
  import Gauge from 'phosphor-svelte/lib/Gauge';
  import User from 'phosphor-svelte/lib/User';
  import { app } from '../app.svelte';
  import { t } from '../i18n.svelte';
  import PikPakAccount from './PikPakAccount.svelte';
  import RealDebridAccount from './RealDebridAccount.svelte';
  import TorBoxAccount from './TorBoxAccount.svelte';

  /** Plan, storage and traffic quota of every connected service that reports them. */
  const connected = $derived(app.accounts.some((account) => account.hasToken && (account.provider === 'realDebrid' || account.provider === 'torBox' || account.provider === 'pikPak')));
</script>

<section class="page">
  <header class="head">
    <h1 class="title">{t('Tài khoản & hạn mức')}</h1>
    <p class="caption">{t('Gói, dung lượng và hạn mức của từng dịch vụ đã kết nối.')}</p>
  </header>
  {#if connected}
    <div class="panels">
      <RealDebridAccount />
      <TorBoxAccount />
      <PikPakAccount />
    </div>
  {:else}
    <div class="empty card">
      <span class="chip ic teal" style="width:48px;height:48px;border-radius:14px"><Gauge size={22} weight="duotone" /></span>
      <p class="caption">{t('Chưa có dịch vụ nào báo thông tin tài khoản. Kết nối Real-Debrid, TorBox hoặc PikPak trong Cài đặt.')}</p>
      <button class="btn" onclick={() => (app.page = 'settings')}><span class="ic blue"><User size={16} weight="duotone" /></span>{t('Kết nối tài khoản')}</button>
    </div>
  {/if}
</section>

<style>
  .page { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .head { display: flex; flex-direction: column; gap: 2px; margin-bottom: 16px; }
  .panels { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 12px; padding-bottom: 24px; }
  .empty { flex: 1; display: flex; flex-direction: column; gap: 12px; align-items: center; justify-content: center; text-align: center; padding: 24px; margin-bottom: 24px; }
</style>
