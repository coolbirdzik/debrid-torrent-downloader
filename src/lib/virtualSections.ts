export interface Section { start: number; count: number }

/** A section begins on its own row, even if the preceding row has empty grid cells. */
export function sectionLayout(count: number, groups: readonly Section[], columns: number, stride: number, headerHeight: number) {
  let height = 0;
  const sections = (groups.length ? groups : [{ start: 0, count }]).map(({ start, count }) => {
    const top = height;
    const content = top + (groups.length ? headerHeight : 0);
    const rows = Math.ceil(count / columns);
    height = content + rows * stride;
    return { start, count, top, content, rows, end: height };
  });

  function sectionAt(value: number, byPixel: boolean) {
    let low = 0, high = sections.length - 1;
    while (low < high) {
      const mid = (low + high) >>> 1;
      const section = sections[mid];
      if (value < (byPixel ? section.end : section.start + section.count)) high = mid;
      else low = mid + 1;
    }
    return low;
  }
  function itemTop(index: number) {
    const section = sections[sectionAt(index, false)];
    return section.content + Math.floor((index - section.start) / columns) * stride;
  }
  function verticalStep(index: number, down: boolean) {
    if (!groups.length || columns === 1 || index < 0) return columns;
    const current = sectionAt(index, false);
    const section = sections[current];
    const col = (index - section.start) % columns;
    if (down) {
      const next = index - col + columns;
      const end = section.start + section.count;
      if (next < end) return Math.min(next + col, end - 1) - index;
      const below = sections[current + 1];
      return below ? below.start + Math.min(col, below.count - 1) - index : columns;
    }
    const above = sections[current - 1];
    if (index - columns >= section.start || !above) return columns;
    const lastRow = above.start + (above.rows - 1) * columns;
    return index - Math.min(lastRow + col, section.start - 1);
  }
  return { sections, height, itemTop, verticalStep, firstSection: (pixel: number) => sectionAt(pixel, true) };
}
