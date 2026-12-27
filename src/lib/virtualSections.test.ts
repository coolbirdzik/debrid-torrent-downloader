import { describe, expect, it } from 'vitest';
import { sectionLayout } from './virtualSections';

describe('virtual section layout', () => {
  it('keeps plain lists and grids at their original offsets', () => {
    expect(sectionLayout(8, [], 1, 52, 42).itemTop(4)).toBe(208);
    const grid = sectionLayout(8, [], 3, 214, 42);
    expect(grid.itemTop(3)).toBe(214);
    expect(grid.height).toBe(642);
  });

  it('starts groups on separate rows and moves vertically across partial rows', () => {
    const layout = sectionLayout(9, [{ start: 0, count: 5 }, { start: 5, count: 1 }, { start: 6, count: 3 }], 3, 100, 40);
    expect(layout.height).toBe(520);
    expect(layout.itemTop(4)).toBe(140);
    expect(layout.itemTop(5)).toBe(280);
    expect(layout.itemTop(6)).toBe(420);
    expect(layout.firstSection(239)).toBe(0);
    expect(layout.firstSection(240)).toBe(1);
    expect(layout.verticalStep(2, true)).toBe(2);
    expect(layout.verticalStep(4, true)).toBe(1);
    expect(layout.verticalStep(5, true)).toBe(1);
    expect(layout.verticalStep(8, false)).toBe(3);
    expect(layout.verticalStep(5, false)).toBe(2);
  });
});
