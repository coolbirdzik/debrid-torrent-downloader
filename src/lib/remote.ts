import { CLOUD_KINDS, PROVIDERS, providerLabel, type AccountInfo, type CloudFilter, type CloudKind, type DeleteOutcome, type Job, type Msg, type Provider, type RemoteTorrent } from './types';
import { emptySelection, reconcileSelection, selectAll, selectItem, selectionKey, type Selection } from './selection';

export interface RemoteRow extends RemoteTorrent {
  provider: Provider;
  account: string;
  kind?: CloudKind;
}

export type RemoteSortColumn = 'name' | 'size' | 'status' | 'added';
export type RemoteSort = { column: RemoteSortColumn; direction: 'asc' | 'desc' } | null;

/** Match Library headers: ascending, descending, then back to the default newest-first list. */
export const nextRemoteSort = (current: RemoteSort, column: RemoteSortColumn): RemoteSort =>
  current?.column !== column ? { column, direction: 'asc' }
    : current.direction === 'asc' ? { column, direction: 'desc' } : null;

/** Sort a display copy, keeping service/account/type identities and the backing list intact for deletion. */
export function sortRemoteRows(rows: RemoteRow[], sort: RemoteSort, locale?: string): RemoteRow[] {
  if (!sort) return rows;
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' });
  const name = (row: RemoteRow) => row.filename || row.id;
  const added = (row: RemoteRow) => row.added ? Date.parse(row.added) : NaN;
  return [...rows].sort((left, right) => {
    let value = 0;
    if (sort.column === 'added') {
      const a = added(left), b = added(right);
      // Unknown dates stay at the bottom in both directions.
      if (Number.isFinite(a) !== Number.isFinite(b)) return Number.isFinite(a) ? -1 : 1;
      if (Number.isFinite(a)) value = a - b;
    } else if (sort.column === 'size') {
      value = left.bytes - right.bytes;
    } else if (sort.column === 'status') {
      value = collator.compare(left.status, right.status) || left.progress - right.progress;
    } else {
      value = collator.compare(name(left), name(right)) || collator.compare(left.id, right.id);
    }
    return (sort.direction === 'desc' ? -value : value)
      || collator.compare(name(left), name(right)) || collator.compare(remoteKey(left), remoteKey(right));
  });
}

export const remoteKey = (row: Pick<RemoteRow, 'provider' | 'account' | 'id' | 'kind'>) =>
  JSON.stringify([row.provider, row.account.toLowerCase(), row.kind ?? 'torrent', row.id]);

export const remoteScope = (provider: Provider, kind: CloudKind) => kind === 'torrent' ? provider : `${provider}|${kind}`;
export const parseRemoteScope = (key: string) => {
  const [provider, kind = 'torrent'] = key.split('|');
  return { provider: provider as Provider, kind: kind as CloudKind };
};

/** The lists one load asks for: TorBox also has Web Downloads and Usenet; the others hold torrents only. */
export const remoteScopes = (providers: Provider[], filter: CloudFilter): { provider: Provider; kind: CloudKind }[] =>
  providers.flatMap((provider) => (filter === 'all' ? provider === 'torBox' ? CLOUD_KINDS : ['torrent' as const] : provider === 'torBox' || filter === 'torrent' ? [filter] : []).map((kind) => ({ provider, kind })));

/** A virtual folder holding every cloud item of one service. */
export interface RemoteFolder {
  provider: Provider;
  key: string;
  accounts: string[];
  rows: RemoteRow[];
  bytes: number;
  done: number;
  newest: string | null;
  failed: boolean;
}

const time = (value: string | null) => {
  const parsed = value ? Date.parse(value) : NaN;
  return Number.isFinite(parsed) ? parsed : -Infinity;
};

/**
 * One folder per service that the current type filter can list, that returned items or that failed to load, in
 * the services' usual order. A service that cannot hold the chosen type (Real-Debrid and Usenet) gets no folder.
 */
export function remoteFolders(rows: RemoteRow[], providers: Provider[], filter: CloudFilter, errors: Partial<Record<string, Msg>> = {}): RemoteFolder[] {
  const failed = new Set(Object.keys(errors).map((scope) => parseRemoteScope(scope).provider));
  const shown = new Set([...remoteScopes(providers, filter).map((scope) => scope.provider), ...rows.map((row) => row.provider), ...failed]);
  return PROVIDERS.filter(({ id }) => shown.has(id)).map(({ id }) => {
    const own = rows.filter((row) => row.provider === id);
    const newest = own.reduce<RemoteRow | null>((best, row) => (time(row.added) > time(best?.added ?? null) ? row : best), null);
    return {
      provider: id,
      key: `folder:${id}`,
      accounts: [...new Set(own.map((row) => row.account))],
      rows: own,
      bytes: own.reduce((sum, row) => sum + row.bytes, 0),
      done: own.filter((row) => row.status === 'downloaded').length,
      newest: newest?.added ?? null,
      failed: failed.has(id)
    };
  });
}

/** Folder headers sort like rows: name, total size, share finished, newest item; no sort keeps the services' order. */
export function sortRemoteFolders(folders: RemoteFolder[], sort: RemoteSort, locale?: string): RemoteFolder[] {
  if (!sort) return folders;
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' });
  const share = (folder: RemoteFolder) => (folder.rows.length ? folder.done / folder.rows.length : -1);
  return [...folders].sort((left, right) => {
    const value = sort.column === 'size' ? left.bytes - right.bytes
      : sort.column === 'status' ? share(left) - share(right)
      : sort.column === 'added' ? (time(left.newest) === time(right.newest) ? 0 : time(left.newest) < time(right.newest) ? -1 : 1)
      : collator.compare(providerLabel(left.provider), providerLabel(right.provider));
    return (sort.direction === 'desc' ? -value : value) || PROVIDERS.findIndex((p) => p.id === left.provider) - PROVIDERS.findIndex((p) => p.id === right.provider);
  });
}

export const remoteQueuedKeys = (jobs: Job[]) => new Set(jobs.flatMap((job) =>
  job.torrentId && job.remoteAccount ? [remoteKey({ provider: job.provider, account: job.remoteAccount, kind: job.cloudKind, id: job.torrentId })] : []));

export const queueableRemoteRows = (rows: RemoteRow[], queued: ReadonlySet<string>) => rows.filter((row) =>
  row.id && !['error', 'magnet_error', 'virus', 'dead'].includes(row.status) && !queued.has(remoteKey(row)));

interface RemoteApi {
  remoteList(provider: Provider, kind?: CloudKind): Promise<{ account: string; torrents: RemoteTorrent[] }>;
  remoteDelete(provider: Provider, ids: string[], listAccount: string, kind?: CloudKind): Promise<DeleteOutcome[]>;
}

export interface RemoteState extends Selection {
  rows: RemoteRow[];
  loading: boolean;
  errors: Partial<Record<string, Msg>>;
  failures: Record<string, Msg>;
  reviewing: RemoteRow[] | null;
  deleting: boolean;
}

export const emptyRemoteState = (): RemoteState => ({
  ...emptySelection(), rows: [], loading: false, errors: {}, failures: {}, reviewing: null, deleting: false
});

const message = (error: unknown): Msg => error && typeof error === 'object' && 'key' in error
  ? error as Msg : { key: String(error), args: [] };

/** Every row and request retains its service and verified account, even if Settings changes in the meantime. */
export class RemoteBrowser {
  state = emptyRemoteState();
  private generation = 0;
  private accounts?: { provider: Provider; hasToken: boolean; account: string | null }[];
  private filter: CloudFilter = 'torrent';

  constructor(private api: RemoteApi, private changed: (state: RemoteState) => void) {}

  private update(patch: Partial<RemoteState>) {
    this.state = { ...this.state, ...patch };
    this.changed(this.state);
  }

  invalidate() { this.generation++; }

  syncAccounts(accounts: AccountInfo[], filter: CloudFilter = this.filter) {
    const next = accounts.map((a) => ({ provider: a.provider, hasToken: a.hasToken, account: a.user?.username.toLowerCase() ?? null }));
    const changed = filter !== this.filter || !this.accounts || this.accounts.length !== next.length || next.some((account) => {
      const previous = this.accounts?.find((a) => a.provider === account.provider);
      // First verification emits a username while the list is loading; that identity is already in the response.
      return !previous || previous.hasToken !== account.hasToken || (previous.account !== null && previous.account !== account.account);
    });
    this.accounts = next;
    return changed ? this.load(next.filter((a) => a.hasToken).map((a) => a.provider), filter) : Promise.resolve();
  }

  async load(providers: Provider[], filter: CloudFilter = this.filter) {
    const generation = ++this.generation;
    this.filter = filter;
    const scopes = remoteScopes(providers, filter);
    this.update({ ...emptyRemoteState(), loading: scopes.length > 0 });
    await Promise.all(scopes.map(async ({ provider, kind }) => {
      try {
        const result = await this.api.remoteList(provider, kind);
        if (generation !== this.generation) return;
        const rows = [...this.state.rows, ...result.torrents.map((torrent) => ({ ...torrent, provider, kind, account: result.account }))];
        const added = (row: RemoteRow) => {
          const time = row.added ? Date.parse(row.added) : NaN;
          return Number.isFinite(time) ? time : -Infinity;
        };
        rows.sort((a, b) => {
          const left = added(a), right = added(b);
          if (left !== right) return right - left;
          return providers.indexOf(a.provider) - providers.indexOf(b.provider) || CLOUD_KINDS.indexOf(a.kind ?? 'torrent') - CLOUD_KINDS.indexOf(b.kind ?? 'torrent');
        });
        this.update({ rows });
      } catch (error) {
        if (generation === this.generation) this.update({ errors: { ...this.state.errors, [remoteScope(provider, kind)]: message(error) } });
      }
    }));
    if (generation === this.generation) this.update({ loading: false });
  }

  clearSelection() {
    if (!this.state.deleting) this.update({ ...emptySelection(), reviewing: null });
  }

  pick(row: RemoteRow, rows: RemoteRow[], modifiers: { ctrl?: boolean; shift?: boolean }, checkbox = false) {
    if (this.state.loading || this.state.reviewing || this.state.deleting) return;
    this.update(selectItem(this.state, rows.map(remoteKey), remoteKey(row), modifiers, checkbox));
  }

  toggle(row: RemoteRow, shift = false, rows = this.state.rows) {
    this.pick(row, rows, { shift }, true);
  }

  keydown(rows: RemoteRow[], event: KeyboardEvent) {
    if (this.state.loading || this.state.reviewing || this.state.deleting) return null;
    const result = selectionKey(this.state, rows.map(remoteKey), event);
    if (result) this.update(result.selection);
    return result;
  }

  /**
   * Select a folder's rows: `replace` makes them the whole selection; `toggle` adds them, or removes them when every
   * one is already selected. Other rows stay as they are, so folders combine like rows do.
   */
  pickRows(rows: RemoteRow[], mode: 'replace' | 'toggle') {
    if (this.state.loading || this.state.reviewing || this.state.deleting) return;
    const keys = rows.map(remoteKey);
    if (mode === 'replace') return this.update(selectAll(keys));
    const all = keys.length > 0 && keys.every((key) => this.state.selected.has(key));
    const selected = new Set(this.state.selected);
    for (const key of keys) all ? selected.delete(key) : selected.add(key);
    this.update({ ...emptySelection(), selected });
  }

  /** Selects exactly the given rows that the service has finished fetching. */
  selectDownloaded(rows: RemoteRow[]) {
    if (this.state.loading || this.state.reviewing || this.state.deleting) return;
    this.update(selectAll(rows.filter((row) => row.status === 'downloaded').map(remoteKey)));
  }

  toggleAll(rows: RemoteRow[]) {
    if (this.state.loading || this.state.reviewing || this.state.deleting) return;
    const allSelected = rows.every((row) => this.state.selected.has(remoteKey(row)));
    this.update(allSelected ? emptySelection() : selectAll(rows.map(remoteKey)));
  }

  review() {
    if (this.state.loading || this.state.deleting) return;
    const reviewing = this.state.rows.filter((row) => this.state.selected.has(remoteKey(row)));
    if (reviewing.length) this.update({ reviewing });
  }

  reviewAll(rows: RemoteRow[]) {
    if (this.state.loading || this.state.reviewing || this.state.deleting || !rows.length) return;
    const current = new Set(this.state.rows.map(remoteKey));
    const reviewing = rows.filter((row) => current.has(remoteKey(row)));
    this.update({ ...selectAll(reviewing.map(remoteKey)), reviewing });
  }

  cancelReview() {
    if (!this.state.deleting) this.update({ reviewing: null });
  }

  async confirmDelete(): Promise<number> {
    if (!this.state.reviewing || this.state.deleting) return 0;
    const generation = this.generation;
    const groups = new Map<string, RemoteRow[]>();
    for (const row of this.state.reviewing) {
      const key = JSON.stringify([row.provider, row.account.toLowerCase(), row.kind ?? 'torrent']);
      const group = groups.get(key);
      if (group) group.push(row);
      else groups.set(key, [row]);
    }
    this.update({ deleting: true, failures: {} });
    let count = 0;
    for (const rows of groups.values()) {
      if (generation !== this.generation) break;
      const { provider, account, kind = 'torrent' } = rows[0];
      const done = new Set<string>();
      const failures: Record<string, Msg> = {};
      try {
        const outcomes = await this.api.remoteDelete(provider, rows.map((row) => row.id), account, kind);
        const byId = new Map(outcomes.map((outcome) => [outcome.id, outcome]));
        for (const row of rows) {
          const outcome = byId.get(row.id);
          if (outcome?.ok) done.add(remoteKey(row));
          else if (outcome?.message) failures[remoteKey(row)] = outcome.message;
        }
      } catch (error) {
        for (const row of rows) failures[remoteKey(row)] = message(error);
      }
      if (generation !== this.generation) break;
      count += done.size;
      const remaining = this.state.rows.filter((row) => !done.has(remoteKey(row)));
      this.update({
        rows: remaining,
        ...reconcileSelection(this.state, remaining.map(remoteKey)),
        failures: { ...this.state.failures, ...failures }
      });
    }
    if (generation === this.generation) this.update({ deleting: false, reviewing: null });
    return count;
  }
}

const FAILED = new Set(['error', 'magnet_error', 'virus', 'dead']);
const WORKING = new Set(['downloading', 'queued', 'magnet_conversion', 'compressing', 'uploading']);
/** Existing translated labels; a status the app does not know is shown as sent. */
const STATUS_LABELS: Record<string, string> = {
  downloaded: 'Sẵn sàng', downloading: 'Dịch vụ đang tải', queued: 'Đang xếp hàng', magnet_conversion: 'Đang lấy metadata',
  compressing: 'Đang đóng gói', uploading: 'Đang chuẩn bị link', waiting_files_selection: 'Chờ chọn file',
  error: 'Lỗi trên dịch vụ', magnet_error: 'Lỗi trên dịch vụ', virus: 'Có virus', dead: 'Torrent chết'
};

/** A cloud item's status in the list: a translated word, plus a percent only while the service is still working on it. */
export function remoteStatus(status: string, progress: number): { label: Msg; percent: string | null; tone: '' | 'success' | 'danger' | 'info' } {
  const known = STATUS_LABELS[status];
  const label: Msg = known ? { key: known, args: [] } : { key: status.replaceAll('_', ' '), args: [] };
  const percent = WORKING.has(status) && Number.isFinite(progress) && progress > 0 && progress < 100 ? `${Math.floor(progress)}%` : null;
  const tone = status === 'downloaded' ? 'success' : FAILED.has(status) ? 'danger' : WORKING.has(status) || status === 'waiting_files_selection' ? 'info' : '';
  return { label, percent, tone };
}
