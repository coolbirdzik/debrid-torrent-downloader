<script lang="ts">
  import { onMount } from 'svelte';
  import ArrowCounterClockwise from 'phosphor-svelte/lib/ArrowCounterClockwise';
  import Copy from 'phosphor-svelte/lib/Copy';
  import FileIcon from 'phosphor-svelte/lib/File';
  import FolderSimple from 'phosphor-svelte/lib/FolderSimple';
  import Hash from 'phosphor-svelte/lib/Hash';
  import Recycle from 'phosphor-svelte/lib/Recycle';
  import { app } from '../app.svelte';
  import { formatBytes } from '../browser';
  import { copyText } from '../clipboard';
  import { t, tm } from '../i18n.svelte';
  import { languageTag } from '../languages';
  import { pikpak } from '../pikpak.svelte';
  import { emptySelection, reconcileSelection, selectAll, selectionControl, selectionKey, selectionMouseDown, selectItem, type Selection } from '../selection';
  import type { PikPakTrashItem } from '../types';
  import CloudErrors from './CloudErrors.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import VirtualList from './VirtualList.svelte';

  /** The PikPak recycle bin: list and restore. The CLI offers no permanent delete or empty. */
  let { onleave }: { onleave?: () => void } = $props();
  const items = $derived(pikpak.trash ?? []);
  const keys = $derived(items.map((item) => item.id));
  let selection = $state<Selection>(emptySelection());
  const selected = $derived(reconcileSelection(selection, keys).selected);
  const picked = $derived(items.filter((item) => selected.has(item.id)));
  const busy = $derived(pikpak.trashLoading || pikpak.restoring);
  const allChecked = $derived(items.length > 0 && picked.length === items.length);
  let listRef: { reveal: (index: number) => void } | undefined = $state();
  let menu: { x: number; y: number } | null = $state(null);

  onMount(() => { if (!pikpak.trash && !pikpak.trashLoading) void pikpak.loadTrash(); });

  const when = (value: string | null) => {
    if (!value) return '—';
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? value : date.toLocaleString(languageTag(app.settings.language), { dateStyle: 'short', timeStyle: 'short' });
  };

  function click(item: PikPakTrashItem, event: MouseEvent) {
    selection = selectItem(selection, keys, item.id, { ctrl: event.ctrlKey || event.metaKey, shift: event.shiftKey });
  }
  function check(item: PikPakTrashItem, event: MouseEvent) {
    event.stopPropagation();
    selection = selectItem(selection, keys, item.id, { shift: event.shiftKey }, true);
  }
  function keydown(event: KeyboardEvent) {
    const leave = !selectionControl(event) && ((event.key === 'Backspace' && !event.altKey && !event.ctrlKey && !event.metaKey) || (event.altKey && (event.key === 'ArrowUp' || event.key === 'ArrowLeft')));
    if (leave && onleave) {
      event.preventDefault();
      onleave();
      return;
    }
    const result = selectionKey(selection, keys, event);
    if (!result) return;
    event.preventDefault();
    selection = result.selection;
    if (result.index !== undefined) {
      listRef?.reveal(result.index);
      (event.currentTarget as HTMLElement).focus();
    }
  }
  function openMenu(item: PikPakTrashItem, event: MouseEvent) {
    event.preventDefault();
    if (busy) return;
    if (!selected.has(item.id)) selection = selectItem(selection, keys, item.id);
    menu = { x: event.clientX, y: event.clientY };
  }
  async function restore() {
    if (await pikpak.restore(picked.map((item) => item.id))) selection = emptySelection();
  }
  function menuItems(): MenuItem[] {
    const list = picked;
    return [
      { label: t('Khôi phục ({0})', list.length), icon: ArrowCounterClockwise, tone: 'green', disabled: busy || list.length === 0, action: restore },
      'separator',
      { label: t('Sao chép tên'), icon: Copy, tone: 'teal', action: () => copyText(list.map((item) => item.name).join('\n'), { key: 'Đã sao chép {0} tên.', args: [String(list.length)] }) },
      { label: t('Sao chép ID'), icon: Hash, tone: 'purple', action: () => copyText(list.map((item) => item.id).join('\n'), { key: 'Đã sao chép {0} ID.', args: [String(list.length)] }) }
    ];
  }
</script>

<p class="note caption">{t('Khôi phục đưa mục về thư mục cũ trên PikPak, không hiện lại thành tác vụ trong danh sách cloud. PikPak CLI chưa hỗ trợ xóa vĩnh viễn hay dọn thùng rác.')}</p>
<CloudErrors items={pikpak.trashError ? [{ title: 'PikPak', detail: t('Thùng rác'), message: tm(pikpak.trashError) }] : []} busy={busy} onretry={() => pikpak.loadTrash()} />
<div class="cols head-row">
  <input type="checkbox" checked={allChecked} indeterminate={picked.length > 0 && !allChecked} disabled={busy || items.length === 0} onchange={() => (selection = allChecked ? emptySelection() : selectAll(keys))} aria-label={t('Chọn / bỏ chọn tất cả')} />
  <span>{t('Tên / ID')}</span><span>{t('Dung lượng')}</span><span>{t('Tự xóa vĩnh viễn lúc')}</span>
</div>
<div class="body">
  {#if pikpak.trashLoading}<div class="indeterminate" role="progressbar" aria-label={t('Đang tải danh sách…')}></div>{/if}
  {#if items.length === 0}
    <div class="empty">
      <span class="chip ic green" style="width:48px;height:48px;border-radius:14px"><Recycle size={22} weight="duotone" /></span>
      <p class="caption">{pikpak.trashLoading ? t('Đang tải danh sách…') : pikpak.trashError ? t('Không có dữ liệu để hiển thị.') : t('Thùng rác PikPak đang trống.')}</p>
    </div>
  {:else}
    <VirtualList bind:this={listRef} items={items} rowHeight={60} key={(item) => item.id} onkeydown={keydown} label={t('Thùng rác PikPak')}>
      {#snippet row(item: PikPakTrashItem)}
        <div class="cols item row-glass" class:on={selected.has(item.id)} role="option" aria-selected={selected.has(item.id)} tabindex="-1" onmousedown={selectionMouseDown} onclick={(e) => click(item, e)} oncontextmenu={(e) => openMenu(item, e)} onkeydown={() => {}}>
          <input type="checkbox" checked={selected.has(item.id)} disabled={busy} onclick={(e) => check(item, e)} aria-label={item.name} />
          <div class="name">
            <span class="ic {item.folder ? 'amber' : 'blue'}">{#if item.folder}<FolderSimple size={20} weight="duotone" />{:else}<FileIcon size={20} weight="duotone" />{/if}</span>
            <div class="names">
              <b class="ell" title={item.name}>{item.name}</b>
              <span class="mono id">{item.id}</span>
            </div>
          </div>
          <span>{item.bytes == null ? '—' : formatBytes(item.bytes)}</span>
          <span class="caption">{when(item.purgeAt)}</span>
        </div>
      {/snippet}
    </VirtualList>
  {/if}
</div>
<footer class="foot">
  <span class="caption">{t('{0} mục trong thùng rác · {1} đã chọn', items.length, picked.length)}</span>
  <button class="btn primary" disabled={busy || picked.length === 0} onclick={restore}><ArrowCounterClockwise size={16} weight="bold" />{pikpak.restoring ? t('Đang khôi phục…') : t('Khôi phục ({0})', picked.length)}</button>
</footer>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menuItems()} onclose={() => (menu = null)} />
{/if}

<style>
  .note { padding: 0 16px 8px; line-height: 1.5; }
  .cols { display: grid; grid-template-columns: 52px minmax(180px, 1fr) 100px 170px; align-items: center; padding-right: 16px; }
  .cols > input { justify-self: center; }
  .head-row { height: 36px; margin: 0 8px; color: var(--muted); font-size: 11px; font-weight: 600; }
  .body { flex: 1; min-height: 0; position: relative; }
  .item { height: 56px; }
  .name { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .names { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .ell { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .id { font-size: 11px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { position: absolute; inset: 0; display: flex; flex-direction: column; gap: 12px; align-items: center; justify-content: center; text-align: center; padding: 24px; }
  .foot { display: flex; align-items: center; justify-content: space-between; padding: 12px 16px; gap: 8px; flex-wrap: wrap; }
  .indeterminate { position: absolute; left: 0; right: 0; top: 0; height: 3px; z-index: 1; background: linear-gradient(90deg, transparent, var(--accent), transparent); background-size: 40% 100%; background-repeat: no-repeat; animation: slide 1.2s linear infinite; }
  @keyframes slide { from { background-position: -40% 0; } to { background-position: 140% 0; } }
</style>
