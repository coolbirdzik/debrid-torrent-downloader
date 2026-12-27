import { sortColumns, statusText, type Entry, type SortColumn } from './browser';
import { providerLabel } from './types';

export interface Grouping {
  enabled: boolean;
  field: SortColumn;
  direction: 'asc' | 'desc';
  threshold: number;
}

export const defaultGrouping: Grouping = {
  enabled: false, field: 'size', direction: 'desc', threshold: 1024 ** 3
};

const storageKey = 'library.grouping.v1';

export function validThreshold(bytes: number) {
  return Number.isSafeInteger(bytes) && bytes > 0;
}

export function loadGrouping(): Grouping {
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null');
    if (saved && typeof saved.enabled === 'boolean' && sortColumns.includes(saved.field)
      && ['asc', 'desc'].includes(saved.direction) && validThreshold(saved.threshold)) return saved;
  } catch { /* The webview may block local storage. */ }
  return { ...defaultGrouping };
}

export function saveGrouping(value: Grouping) {
  try { localStorage.setItem(storageKey, JSON.stringify(value)); } catch { /* Still usable in this session. */ }
}

export type GroupKey = number | string | null;
export interface GroupHeading {
  key: GroupKey;
  start: number;
  count: number;
  size: number;
}

/** Preserve the selected sort within each bucket. Keys come from visible entries, never from a fixed set of groups. */
export function groupEntries(entries: Entry[], settings: Grouping, status: (entry: Entry) => string = statusText) {
  const groups: GroupHeading[] = [];
  if (!settings.enabled) return { entries, groups };
  const buckets = new Map<GroupKey, Entry[]>();
  const days = new Map<number, number>();
  function keyOf(entry: Entry): GroupKey {
    switch (settings.field) {
      case 'name': {
        const first = entry.name.trimStart().normalize().match(/^./u)?.[0] ?? '';
        if (/\p{N}/u.test(first)) return '0–9';
        return /\p{L}/u.test(first) ? first.toUpperCase() : '#';
      }
      case 'size': return entry.pending ? null : Number(entry.size >= settings.threshold);
      case 'added': {
        if (!entry.addedAt) return null;
        if (!days.has(entry.addedAt)) days.set(entry.addedAt, new Date(entry.addedAt).setHours(0, 0, 0, 0));
        return days.get(entry.addedAt)!;
      }
      case 'source': return providerLabel(entry.draft.provider);
      case 'status': return status(entry);
    }
  }
  for (const entry of entries) {
    const key = keyOf(entry);
    const bucket = buckets.get(key);
    if (bucket) bucket.push(entry);
    else buckets.set(key, [entry]);
  }
  const keys = [...buckets.keys()].sort((a, b) => {
    if (a === null || b === null) return Number(a === null) - Number(b === null);
    const order = typeof a === 'number' && typeof b === 'number' ? a - b : String(a).localeCompare(String(b));
    return settings.direction === 'asc' ? order : -order;
  });
  const ordered: Entry[] = [];
  for (const key of keys) {
    const bucket = buckets.get(key)!;
    const group = { key, start: ordered.length, count: bucket.length, size: 0 };
    for (const entry of bucket) {
      group.size += entry.size;
      ordered.push(entry);
    }
    groups.push(group);
  }
  return { entries: ordered, groups };
}
