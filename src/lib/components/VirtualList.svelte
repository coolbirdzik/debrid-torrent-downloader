<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';
  import { sectionLayout, type Section } from '../virtualSections';

  interface Props {
    items: T[];
    rowHeight: number;
    /** Grid mode: fixed tile width; rows hold as many tiles as fit. */
    tileWidth?: number;
    gap?: number;
    key: (item: T) => string;
    row: Snippet<[T, number]>;
    groups?: readonly Section[];
    heading?: Snippet<[number]>;
    onkeydown?: (event: KeyboardEvent) => void;
    label?: string;
    role?: 'listbox' | 'list';
  }

  let { items, rowHeight, tileWidth, gap = 8, key, row, groups = [], heading, onkeydown, label, role = 'listbox' }: Props = $props();

  let viewport: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let height = $state(400);
  let width = $state(800);

  const perRow = $derived(tileWidth ? Math.max(1, Math.floor((width - 16 + gap) / (tileWidth + gap))) : 1);
  const stride = $derived(rowHeight + (tileWidth ? gap : 0));
  const headerHeight = 42;
  const layout = $derived(sectionLayout(items.length, groups, perRow, stride, headerHeight));
  const visible = $derived.by(() => {
    const cells: { index: number; item: T; top: number; column: number }[] = [];
    const headers: { index: number; top: number }[] = [];
    const from = scrollTop - 4 * stride, to = scrollTop + height + 4 * stride;
    for (let i = layout.firstSection(from); i < layout.sections.length; i++) {
      const section = layout.sections[i];
      if (section.top >= to) break;
      if (groups.length && section.content >= from) headers.push({ index: i, top: section.top });
      const first = Math.max(0, Math.floor((from - section.content) / stride));
      const last = Math.min(section.rows, Math.ceil((to - section.content) / stride));
      for (let r = first; r < last; r++) for (let c = 0; c < perRow; c++) {
        const index = section.start + r * perRow + c;
        if (index >= section.start + section.count) break;
        cells.push({ index, item: items[index], top: section.content + r * stride, column: c });
      }
    }
    return { cells, headers };
  });

  let frame = 0;
  function onscroll() {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      scrollTop = viewport?.scrollTop ?? 0;
    });
  }

  /** Scroll so a row is visible (keyboard navigation). */
  export function columns() { return perRow; }
  export function verticalStep(index: number, down: boolean) { return layout.verticalStep(index, down); }

  export function reveal(index: number) {
    if (!viewport) return;
    const top = index === 0 ? 0 : layout.itemTop(index);
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + rowHeight > viewport.scrollTop + height) viewport.scrollTop = top + rowHeight - height;
  }
</script>

<!-- A scrollable read-only list is focusable so keyboard users can review offscreen items. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="viewport" bind:this={viewport} bind:clientHeight={height} bind:clientWidth={width} {onscroll} {onkeydown} {role} aria-multiselectable={role === 'listbox' ? true : undefined} aria-label={label} tabindex="0">
  <div class="space" style:height="{layout.height}px">
    {#if heading}
      {#each visible.headers as header (header.index)}
        <div class="cell" style:top="{header.top}px" style:height="{headerHeight}px" style:width="100%">
          {@render heading(header.index)}
        </div>
      {/each}
    {/if}
    {#each visible.cells as { index, item, top, column } (key(item))}
      <div
        class="cell"
        style:top="{top}px"
        style:height="{rowHeight}px"
        style:left={tileWidth ? `${8 + column * (tileWidth + gap)}px` : '0'}
        style:width={tileWidth ? `${tileWidth}px` : '100%'}
      >
        {@render row(item, index)}
      </div>
    {/each}
  </div>
</div>

<style>
  .viewport { position: relative; overflow-y: auto; height: 100%; outline: none; }
  .space { position: relative; width: 100%; }
  .cell { position: absolute; }
</style>
