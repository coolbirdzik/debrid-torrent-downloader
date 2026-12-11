<script lang="ts">
  import ArrowClockwise from 'phosphor-svelte/lib/ArrowClockwise';
  import WarningCircle from 'phosphor-svelte/lib/WarningCircle';
  import { t } from '../i18n.svelte';

  /** Load errors as one tidy alert: a line per service (and the data types that failed), long text clamped. */
  let { items, busy = false, onretry }: { items: { title: string; detail?: string; message: string }[]; busy?: boolean; onretry?: () => void } = $props();
</script>

{#if items.length}
  <div class="alert" role="alert">
    <span class="icon"><WarningCircle size={18} weight="duotone" /></span>
    <ul>
      {#each items as item (`${item.title}|${item.detail}|${item.message}`)}
        <li>
          <b>{item.title}</b>{#if item.detail}<span class="detail">{item.detail}</span>{/if}
          <span class="message" title={item.message}>{item.message}</span>
        </li>
      {/each}
    </ul>
    {#if onretry}<button class="btn outline retry" disabled={busy} onclick={onretry}><ArrowClockwise size={14} weight="bold" />{t('Thử lại')}</button>{/if}
  </div>
{/if}

<style>
  .alert { display: flex; align-items: flex-start; gap: 10px; margin: 0 16px 8px; padding: 10px 12px; border-radius: 12px; background: var(--danger-soft); color: var(--ink); font-size: 12px; }
  .icon { color: var(--danger); display: inline-flex; padding-top: 1px; flex: none; }
  ul { flex: 1; min-width: 0; margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 6px; max-height: 96px; overflow-y: auto; }
  li { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 8px; row-gap: 2px; min-width: 0; line-height: 1.45; }
  b { color: var(--danger); font-weight: 600; }
  .detail { color: var(--muted); font-size: 11px; }
  .message { flex-basis: 100%; min-width: 0; color: var(--ink); overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; word-break: break-word; }
  .retry { flex: none; min-height: 28px; padding: 0 10px; font-size: 12px; gap: 6px; }
</style>
