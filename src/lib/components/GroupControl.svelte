<script lang="ts">
  import Stack from 'phosphor-svelte/lib/Stack';
  import CaretDown from 'phosphor-svelte/lib/CaretDown';
  import Check from 'phosphor-svelte/lib/Check';
  import { sortColumns, type SortColumn } from '../browser';
  import { validThreshold, type Grouping } from '../grouping';
  import { library } from '../library.svelte';
  import { t } from '../i18n.svelte';

  let { labels, height, onchange }: {
    labels: Record<SortColumn, string>; height: number; onchange: () => void;
  } = $props();
  const settings = $derived(library.grouping);
  let box: HTMLDivElement;
  let trigger: HTMLButtonElement;
  let open = $state(false);
  const units = { KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3, TB: 1024 ** 4 };
  let unit = $state<keyof typeof units>('GB');
  let amount = $state<number | undefined>(1);
  const bytes = $derived(Math.round((amount ?? 0) * units[unit]));

  function change(patch: Partial<Grouping>) {
    library.setGrouping(patch);
    onchange();
  }

  function toggleMenu() {
    open = !open;
    if (!open) return;
    unit = settings.threshold >= units.TB ? 'TB' : settings.threshold >= units.GB ? 'GB' : settings.threshold >= units.MB ? 'MB' : 'KB';
    amount = settings.threshold / units[unit];
  }

  function choose(field: SortColumn) {
    const direction = field === settings.field ? settings.direction : field === 'added' || field === 'size' ? 'desc' : 'asc';
    change({ enabled: true, field, direction });
  }
</script>

<svelte:window
  onpointerdown={(event) => { if (open && !box.contains(event.target as Node)) open = false; }}
  onkeydown={(event) => { if (open && event.key === 'Escape') { open = false; trigger.focus(); } }}
  onblur={() => open = false}
/>

<div class="group-control" bind:this={box}>
  <div class="split" class:on={settings.enabled}>
    <button type="button" class="btn toggle" aria-pressed={settings.enabled} aria-label={t('Gom nhóm')}
      title={t('Nhóm theo') + ' · ' + labels[settings.field]} onclick={() => { open = false; change({ enabled: !settings.enabled }); }}>
      <Stack size={16} weight="bold" />
      <span>{settings.enabled ? labels[settings.field] : t('Gom nhóm')}</span>
    </button>
    <button type="button" class="btn options" bind:this={trigger} aria-label={t('Nhóm theo')} title={t('Nhóm theo')}
      aria-expanded={open} aria-haspopup="dialog" onclick={toggleMenu}><CaretDown size={12} weight="bold" /></button>
  </div>
  {#if open}
    <div class="panel menu-glass" role="dialog" aria-label={t('Nhóm theo')} style:max-height="{height - 64}px">
      <div class="heading"><b>{t('Nhóm theo')}</b>
        <button type="button" class="btn order" disabled={!settings.enabled} title={t('Thứ tự nhóm')}
          onclick={() => change({ direction: settings.direction === 'desc' ? 'asc' : 'desc' })}>
          {settings.direction === 'desc' ? t('Giảm dần') + ' ↓' : t('Tăng dần') + ' ↑'}
        </button>
      </div>
      <div role="group" aria-label={t('Nhóm theo')}>
        <button class="choice" aria-pressed={!settings.enabled} onclick={() => change({ enabled: false })}>
          {t('Không gom nhóm')}{#if !settings.enabled}<Check size={15} weight="bold" />{/if}
        </button>
        {#each sortColumns as field}
          {@const active = settings.enabled && settings.field === field}
          <button class="choice" aria-pressed={active} onclick={() => choose(field)}>
            {labels[field]}{#if active}<Check size={15} weight="bold" />{/if}
          </button>
        {/each}
      </div>
      {#if settings.enabled && settings.field === 'size'}
        <form onsubmit={(event) => {
          event.preventDefault();
          if (validThreshold(bytes)) change({ threshold: bytes });
        }}>
          <label class="caption" for="group-limit">{t('Mốc dung lượng')}</label>
          <div class="limits">
            <input id="group-limit" type="number" min="0" required step="any" bind:value={amount} aria-invalid={!validThreshold(bytes)} />
            <select bind:value={unit} aria-label={t('Đơn vị')}>
              {#each Object.keys(units) as key}<option value={key}>{key}</option>{/each}
            </select>
            <button type="submit" class="btn primary" disabled={!validThreshold(bytes) || bytes === settings.threshold}>{t('Áp dụng')}</button>
          </div>
        </form>
      {/if}
    </div>
  {/if}
</div>

<style>
  .group-control { position: relative; }
  .split { display: flex; align-items: center; background: var(--subtle); border-radius: 999px; }
  .split.on { background: var(--chosen-bg); }
  .split .btn { color: var(--ink); }
  .split.on .btn { color: var(--chosen-ink); }
  .split.on .btn:hover { background: var(--accent-hover); color: var(--on-accent); }
  .split .toggle { padding-right: 7px; border-radius: 999px 0 0 999px; }
  .toggle span { max-width: 112px; overflow: hidden; text-overflow: ellipsis; }
  .split .options { padding: 0 10px 0 7px; border-radius: 0 999px 999px 0; }
  .panel { position: absolute; top: calc(100% + 8px); z-index: 25; right: 0; min-width: 278px; width: max-content; overflow: auto; padding: 8px; border-radius: 16px; }
  .heading, .choice { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 7px 10px; }
  .heading { padding-block: 0 6px; }
  .order { padding: 5px 7px; }
  .choice { width: 100%; border-radius: 10px; font-size: 12px; }
  .choice:hover { background: var(--hover); }
  .choice[aria-pressed='true'] { background: var(--selected); color: var(--info); font-weight: 600; }
  form { border-top: 1px solid var(--track); padding: 10px 6px 5px; margin-top: 6px; }
  .limits { display: flex; gap: 6px; margin-top: 6px; }
  input { background: var(--well); color: var(--ink); width: 88px; border-radius: 10px; border: 0; padding: 8px; }
  input[aria-invalid='true'] { box-shadow: inset 0 0 0 1px var(--danger); }
  select { width: 72px; }
  .limits .btn { flex: 1; padding: 6px 12px; min-height: 36px; }
  @media (max-width: 1100px) { .toggle span { display: none; } .split .toggle { padding-left: 10px; } }
  @media (max-height: 760px) {
    .panel { padding: 6px; }
    .heading { padding-bottom: 2px; }
    .choice { padding-block: 4px; }
    form { padding-block: 5px 0; margin-top: 3px; }
    .limits { margin-top: 3px; }
    .order, select, .limits .btn { min-height: 28px; padding-block: 4px; }
    input { padding-block: 4px; }
  }
</style>
