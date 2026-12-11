import { describe, expect, it, vi } from 'vitest';
import { emptyRemoteState, nextRemoteSort, queueableRemoteRows, RemoteBrowser, remoteFolders, remoteKey, remoteQueuedKeys, remoteStatus, sortRemoteFolders, sortRemoteRows, type RemoteRow, type RemoteSortColumn } from './remote';
import type { AccountInfo, CloudKind, Job, RemoteTorrent } from './types';

const torrent: RemoteTorrent = { id: 'same-id', filename: 'Movie', bytes: 100, progress: 100, status: 'downloaded', added: null, speed: null, seeders: null };
const response = (account: string) => ({ account, torrents: [torrent] });
const deferred = <T>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
};

it('adds eligible cloud items while distinguishing queued copies by service, account and cloud type', () => {
  const row = { ...torrent, provider: 'torBox', account: 'alice' } as const;
  const web = { ...row, kind: 'webDownload' } as const;
  const usenet = { ...row, kind: 'usenet', status: 'downloading' } as const;
  const otherAccount = { ...row, account: 'bob' };
  const otherService = { ...row, provider: 'realDebrid' } as const;
  const failed = { ...row, id: 'failed', status: 'error' };
  const queued = { provider: 'torBox', remoteAccount: 'ALICE', torrentId: row.id } as Job;
  const keys = remoteQueuedKeys([queued, { ...queued, cloudKind: 'webDownload' }]);
  expect(queueableRemoteRows([row, web, usenet, otherAccount, otherService, failed], keys)).toEqual([usenet, otherAccount, otherService]);
});

describe('cloud column sorting', () => {
  const rows: RemoteRow[] = [
    { ...torrent, provider: 'realDebrid', account: 'rd', id: '10', filename: 'Episode 10', bytes: 300, status: 'downloading', progress: 20, added: '2026-11-05T00:00:00Z' },
    { ...torrent, provider: 'torBox', account: 'tb', kind: 'webDownload', id: '2', filename: 'episode 2', bytes: 20, status: 'downloaded', progress: 100, added: '2026-11-07T00:00:00Z' },
    { ...torrent, provider: 'torBox', account: 'tb', id: '1', filename: 'Episode 1', bytes: 100, status: 'downloading', progress: 80, added: '2026-11-06T00:00:00Z' }
  ];

  it.each<{ column: RemoteSortColumn; ascending: string[]; descending: string[] }>([
    { column: 'name', ascending: ['1', '2', '10'], descending: ['10', '2', '1'] },
    { column: 'size', ascending: ['2', '1', '10'], descending: ['10', '1', '2'] },
    { column: 'status', ascending: ['2', '10', '1'], descending: ['1', '10', '2'] },
    { column: 'added', ascending: ['10', '1', '2'], descending: ['2', '1', '10'] }
  ])('sorts $column in both directions without changing the underlying rows', ({ column, ascending, descending }) => {
    expect(sortRemoteRows(rows, { column, direction: 'asc' }).map((row) => row.id)).toEqual(ascending);
    expect(sortRemoteRows(rows, { column, direction: 'desc' }).map((row) => row.id)).toEqual(descending);
    expect(rows.map((row) => row.id)).toEqual(['10', '2', '1']);
    expect(sortRemoteRows(rows, null)).toBe(rows);
  });

  it('keeps missing and invalid dates last in either direction', () => {
    const unknown = [{ ...rows[0], id: 'missing', added: null }, { ...rows[0], id: 'invalid', added: 'invalid' }];
    for (const direction of ['asc', 'desc'] as const) {
      const sorted = sortRemoteRows([...unknown, rows[1]], { column: 'added', direction });
      expect(sorted[0]).toBe(rows[1]);
      expect(new Set(sorted.slice(1).map((row) => row.id))).toEqual(new Set(['missing', 'invalid']));
    }
  });

  it('uses numeric IDs for unnamed items and equal names', () => {
    const equalNames = [{ ...rows[0], id: '10', filename: '' }, { ...rows[0], id: '2', filename: '' }];
    expect(sortRemoteRows(equalNames, { column: 'name', direction: 'asc' }).map((row) => row.id)).toEqual(['2', '10']);
    expect(sortRemoteRows(equalNames.map((row) => ({ ...row, filename: 'Same name' })), { column: 'name', direction: 'desc' }).map((row) => row.id)).toEqual(['10', '2']);
  });

  it('cycles ascending, descending, default and starts a different column ascending', () => {
    const asc = nextRemoteSort(null, 'name');
    const desc = nextRemoteSort(asc, 'name');
    expect(asc).toEqual({ column: 'name', direction: 'asc' });
    expect(desc).toEqual({ column: 'name', direction: 'desc' });
    expect(nextRemoteSort(desc, 'name')).toBeNull();
    expect(nextRemoteSort(desc, 'size')).toEqual({ column: 'size', direction: 'asc' });
  });

  it('keeps selection identities and uses the sorted range when reviewing deletion', async () => {
    const api = {
      remoteList: vi.fn(async () => ({ account: 'user', torrents: rows.map((row) => ({ ...row, provider: undefined, account: undefined })) })),
      remoteDelete: vi.fn(async (_provider: string, ids: string[]) => ids.map((id) => ({ id, ok: true, message: null })))
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid']);
    const ascending = sortRemoteRows(remote.state.rows, { column: 'name', direction: 'asc' });
    remote.pick(ascending[0], ascending, {});
    const descending = sortRemoteRows(remote.state.rows, { column: 'name', direction: 'desc' });
    expect(remote.state.selected).toEqual(new Set([remoteKey(ascending[0])]));
    remote.pick(descending[1], descending, { shift: true });
    expect(remote.state.selected).toEqual(new Set(descending.slice(1).map(remoteKey)));
    remote.review();
    expect(new Set(remote.state.reviewing?.map((row) => row.id))).toEqual(new Set(['1', '2']));
    expect(await remote.confirmDelete()).toBe(2);
    expect(api.remoteDelete).toHaveBeenCalledWith('realDebrid', ['2', '1'], 'user', 'torrent');
    expect(remote.state.rows.map((row) => row.id)).toEqual(['10']);
  });
});

describe('remote torrents across accounts', () => {
  it('selects ranges only inside the visible provider and freezes selection during review', async () => {
    const api = {
      remoteList: vi.fn(async () => ({ account: 'user', torrents: Array.from({ length: 5 }, (_, index) => ({ ...torrent, id: String(index) })) })),
      remoteDelete: vi.fn()
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox']);
    const visible = remote.state.rows.filter((row) => row.provider === 'torBox');
    remote.toggle(visible[1], false, visible);
    remote.toggle(visible[4], true, visible);
    expect([...remote.state.selected]).toEqual(visible.slice(1).map(remoteKey));
    remote.toggle(visible[2], true, visible);
    expect([...remote.state.selected]).toEqual(visible.slice(3).map(remoteKey));
    remote.pick(visible[0], visible, {});
    remote.pick(visible[4], visible, { shift: true });
    remote.pick(visible[2], visible, { shift: true });
    expect([...remote.state.selected]).toEqual(visible.slice(0, 3).map(remoteKey));
    remote.review();
    remote.toggle(visible[4], true, visible);
    remote.toggleAll(visible);
    expect(remote.state.reviewing).toEqual(visible.slice(0, 3));
    expect([...remote.state.selected]).toEqual(visible.slice(0, 3).map(remoteKey));
  });

  it('orders cloud items by newest added time across providers and types, with unknown dates last', async () => {
    const api = {
      remoteList: vi.fn(async (provider: string, kind?: CloudKind) => ({ account: 'user', torrents: [{
        ...torrent, id: `${provider}-${kind}`,
        added: provider === 'realDebrid' ? '2026-11-01T00:00:00Z' : kind === 'torrent' ? '2026-11-07T00:00:00Z' : kind === 'webDownload' ? null : 'invalid'
      }] })), remoteDelete: vi.fn()
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox'], 'all');
    expect(remote.state.rows.map((row) => row.id)).toEqual(['torBox-torrent', 'realDebrid-torrent', 'torBox-webDownload', 'torBox-usenet']);
  });

  it('shows a fast service while another list is still pending', async () => {
    const slow = deferred<ReturnType<typeof response>>();
    const fast = deferred<ReturnType<typeof response>>();
    const api = { remoteList: vi.fn().mockReturnValueOnce(slow.promise).mockReturnValueOnce(fast.promise), remoteDelete: vi.fn() };
    const remote = new RemoteBrowser(api, () => {});
    const loading = remote.load(['realDebrid', 'torBox']);
    fast.resolve(response('tb-user'));
    await fast.promise;
    expect(remote.state.rows.map((row) => row.provider)).toEqual(['torBox']);
    expect(remote.state.loading).toBe(true);
    slow.resolve(response('rd-user'));
    await loading;
    expect(remote.state.rows.map((row) => row.provider)).toEqual(['realDebrid', 'torBox']);
    expect(remote.state.loading).toBe(false);
  });

  it('does not restart lists on first verification, but clears them when a token or known account changes', async () => {
    const api = { remoteList: vi.fn(async () => response('user')), remoteDelete: vi.fn() };
    const remote = new RemoteBrowser(api, () => {});
    const account: AccountInfo = { provider: 'realDebrid', hasToken: true, user: null };
    await remote.syncAccounts([account]);
    const verified = { ...account, user: { username: 'user', kind: 'premium', premium: 1000, allows_downloads: true } };
    await remote.syncAccounts([verified]);
    expect(api.remoteList).toHaveBeenCalledTimes(1);
    await remote.syncAccounts([{ ...verified, user: { ...verified.user, username: 'USER' } }]);
    expect(api.remoteList).toHaveBeenCalledTimes(1);
    await remote.syncAccounts([account]);
    expect(api.remoteList).toHaveBeenCalledTimes(2);
    await remote.syncAccounts([{ ...account, hasToken: false }]);
    expect(remote.state.rows).toEqual([]);
    expect(remote.state.selected.size).toBe(0);
  });

  it('lists multiple services independently and keeps successful lists when another service fails', async () => {
    const api = {
      remoteList: vi.fn(async (provider: string) => {
        if (provider === 'allDebrid') throw { key: 'invalid token', args: [] };
        return response(provider === 'torBox' ? 'tb-user' : 'rd-user');
      }),
      remoteDelete: vi.fn()
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox', 'allDebrid']);
    expect(remote.state.rows.map((row) => [row.provider, row.account, row.id])).toEqual([
      ['realDebrid', 'rd-user', 'same-id'], ['torBox', 'tb-user', 'same-id']
    ]);
    expect(new Set(remote.state.rows.map(remoteKey)).size).toBe(2);
    expect(remote.state.errors).toEqual({ allDebrid: { key: 'invalid token', args: [] } });
    expect(remote.state.loading).toBe(false);
  });

  it('ignores a late list after a reload or page exit', async () => {
    const old = deferred<ReturnType<typeof response>>();
    const api = { remoteList: vi.fn().mockReturnValueOnce(old.promise).mockResolvedValue(response('new-user')), remoteDelete: vi.fn() };
    const changed = vi.fn();
    const remote = new RemoteBrowser(api, changed);
    const pending = remote.load(['realDebrid']);
    await remote.load(['torBox']);
    old.resolve(response('old-user'));
    await pending;
    expect(remote.state.rows[0].account).toBe('new-user');
    expect(remote.state.rows[0].provider).toBe('torBox');

    const exiting = deferred<ReturnType<typeof response>>();
    api.remoteList.mockReturnValueOnce(exiting.promise);
    const loading = remote.load(['realDebrid']);
    remote.invalidate();
    changed.mockClear();
    exiting.resolve(response('old-user'));
    await loading;
    expect(changed).not.toHaveBeenCalled();
  });

  it('sends deletion to each captured provider and account, isolating matching IDs and failures', async () => {
    const error = { key: 'token changed', args: [] };
    const api = {
      remoteList: vi.fn(async (provider: string) => response(provider === 'torBox' ? 'tb-user' : 'rd-user')),
      remoteDelete: vi.fn(async (provider: string) => {
        if (provider === 'realDebrid') throw error;
        return [{ id: torrent.id, ok: true, message: null }];
      })
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox']);
    const [rd, tb] = remote.state.rows;
    remote.toggleAll(remote.state.rows);
    remote.review();
    expect(await remote.confirmDelete()).toBe(1);
    expect(api.remoteDelete.mock.calls).toEqual([
      ['realDebrid', ['same-id'], 'rd-user', 'torrent'], ['torBox', ['same-id'], 'tb-user', 'torrent']
    ]);
    expect(remote.state.rows).toEqual([rd]);
    expect(remote.state.selected).toEqual(new Set([remoteKey(rd)]));
    expect(remote.state.failures).toEqual({ [remoteKey(rd)]: error });
    expect(remote.state.failures[remoteKey(tb)]).toBeUndefined();
    expect(remote.state.reviewing).toBeNull();
    expect(remote.state.deleting).toBe(false);
  });

  it('reviews only selected rows and prevents changing the reviewed selection', async () => {
    const api = { remoteList: vi.fn(async (provider: string) => response(provider)), remoteDelete: vi.fn() };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox']);
    const [rd, tb] = remote.state.rows;
    remote.toggle(rd);
    remote.review();
    remote.toggle(tb);
    remote.toggleAll(remote.state.rows);
    expect(remote.state.reviewing).toEqual([rd]);
    expect(remote.state.selected).toEqual(new Set([remoteKey(rd)]));
    remote.cancelReview();
    remote.clearSelection();
    expect(remote.state.selected.size).toBe(0);
  });

  it('ignores an old delete response after reload and does not delete the remaining groups', async () => {
    const pending = deferred<{ id: string; ok: boolean; message: null }[]>();
    const api = { remoteList: vi.fn(async () => response('user')), remoteDelete: vi.fn(() => pending.promise) };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox']);
    remote.toggleAll(remote.state.rows);
    remote.review();
    const deleting = remote.confirmDelete();
    await remote.load(['realDebrid', 'torBox']);
    pending.resolve([{ id: torrent.id, ok: true, message: null }]);
    await deleting;
    expect(remote.state.rows).toHaveLength(2);
    expect(api.remoteDelete).toHaveBeenCalledTimes(1);
    expect(remote.state.deleting).toBe(false);
  });

  it('matches queue badges by provider, account and ID, ignoring username casing', () => {
    const row = { ...torrent, provider: 'realDebrid' as const, account: 'rd-user' };
    const job = { provider: 'realDebrid', torrentId: 'same-id', remoteAccount: 'RD-User' } as Job;
    const keys = remoteQueuedKeys([job]);
    expect(keys.has(remoteKey(row))).toBe(true);
    expect(keys.has(remoteKey({ ...row, provider: 'torBox' }))).toBe(false);
    expect(keys.has(remoteKey({ ...row, account: 'someone-else' }))).toBe(false);
    expect(keys.has(remoteKey({ ...row, kind: 'webDownload' }))).toBe(false);
    expect(remoteQueuedKeys([{ ...job, remoteAccount: null }]).size).toBe(0);
  });

  it('reviews and deletes every visible cloud item with its exact type, even when IDs overlap', async () => {
    const api = {
      remoteList: vi.fn(async () => response('user')),
      remoteDelete: vi.fn(async (_provider: string, ids: string[], _account: string, _kind?: CloudKind) => ids.map((id) => ({ id, ok: true, message: null })))
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['realDebrid', 'torBox'], 'all');
    expect(remote.state.rows).toHaveLength(4);
    expect(new Set(remote.state.rows.map(remoteKey)).size).toBe(4);
    const visible = remote.state.rows.filter((row) => row.provider === 'torBox');
    remote.reviewAll(visible);
    expect(remote.state.reviewing).toEqual(visible);
    expect(await remote.confirmDelete()).toBe(3);
    expect(api.remoteDelete.mock.calls).toEqual([
      ['torBox', ['same-id'], 'user', 'torrent'],
      ['torBox', ['same-id'], 'user', 'webDownload'],
      ['torBox', ['same-id'], 'user', 'usenet']
    ]);
    expect(remote.state.rows.map((row) => row.provider)).toEqual(['realDebrid']);
  });

  it('keeps successful types visible and identifies the failed type separately', async () => {
    const api = {
      remoteList: vi.fn(async (_provider: string, kind?: CloudKind) => {
        if (kind === 'webDownload') throw { key: 'webdl unavailable', args: [] };
        return response('user');
      }), remoteDelete: vi.fn()
    };
    const remote = new RemoteBrowser(api, () => {});
    await remote.load(['torBox'], 'all');
    expect(remote.state.rows.map((row) => row.kind)).toEqual(['torrent', 'usenet']);
    expect(remote.state.errors).toEqual({ 'torBox|webDownload': { key: 'webdl unavailable', args: [] } });
    await remote.load(['realDebrid', 'torBox'], 'usenet');
    expect(remote.state.rows.map((row) => [row.provider, row.kind])).toEqual([['torBox', 'usenet']]);
  });
});

describe('service folders', () => {
  const row = (provider: RemoteRow['provider'], id: string, overrides: Partial<RemoteRow> = {}): RemoteRow =>
    ({ ...torrent, provider, account: provider === 'torBox' ? 'tb' : 'rd', id, ...overrides });
  const rows = [
    row('torBox', '1', { bytes: 300, status: 'downloading', added: '2026-11-06T00:00:00Z' }),
    row('realDebrid', '2', { bytes: 50, added: '2026-11-01T00:00:00Z' }),
    row('torBox', '3', { bytes: 200, kind: 'usenet', added: '2026-11-08T00:00:00Z' }),
    row('realDebrid', '4', { bytes: 25, added: null })
  ];

  it('groups items per service in the usual service order, with totals and the newest date', () => {
    const folders = remoteFolders(rows, ['torBox', 'realDebrid'], 'all');
    expect(folders.map((f) => [f.provider, f.rows.map((r) => r.id), f.bytes, f.done, f.newest, f.accounts])).toEqual([
      ['realDebrid', ['2', '4'], 75, 2, '2026-11-01T00:00:00Z', ['rd']],
      ['torBox', ['1', '3'], 500, 1, '2026-11-08T00:00:00Z', ['tb']]
    ]);
  });

  it('shows a connected service with no items, but not one that cannot hold the chosen type', () => {
    expect(remoteFolders([], ['realDebrid', 'allDebrid'], 'all').map((f) => [f.provider, f.rows.length])).toEqual([['realDebrid', 0], ['allDebrid', 0]]);
    expect(remoteFolders([], ['realDebrid', 'torBox'], 'usenet').map((f) => f.provider)).toEqual(['torBox']);
    const failed = remoteFolders([], ['realDebrid'], 'usenet', { realDebrid: { key: 'boom', args: [] } });
    expect(failed.map((f) => [f.provider, f.failed])).toEqual([['realDebrid', true]]);
  });

  it('sorts folders by the column headers and keeps the service order without a sort', () => {
    const folders = remoteFolders(rows, ['realDebrid', 'torBox'], 'all');
    expect(sortRemoteFolders(folders, null)).toBe(folders);
    expect(sortRemoteFolders(folders, { column: 'size', direction: 'desc' }).map((f) => f.provider)).toEqual(['torBox', 'realDebrid']);
    expect(sortRemoteFolders(folders, { column: 'status', direction: 'asc' }).map((f) => f.provider)).toEqual(['torBox', 'realDebrid']);
    expect(sortRemoteFolders(folders, { column: 'added', direction: 'asc' }).map((f) => f.provider)).toEqual(['realDebrid', 'torBox']);
    expect(sortRemoteFolders(folders, { column: 'name', direction: 'desc' }).map((f) => f.provider)).toEqual(['torBox', 'realDebrid']);
  });

  it('selects or clears a whole folder without touching other selected items', () => {
    let state = emptyRemoteState();
    const browser = new RemoteBrowser({ remoteList: vi.fn(), remoteDelete: vi.fn() }, (next) => (state = next));
    const [rd, tb] = remoteFolders(rows, ['realDebrid', 'torBox'], 'all');
    browser.pickRows(rd.rows, 'replace');
    browser.pickRows(tb.rows.slice(0, 1), 'toggle');
    browser.pickRows(tb.rows, 'toggle');
    expect(state.selected).toEqual(new Set(rows.map(remoteKey)));
    browser.pickRows(tb.rows, 'toggle');
    expect(state.selected).toEqual(new Set(rd.rows.map(remoteKey)));
    browser.pickRows(tb.rows, 'replace');
    expect(state.selected).toEqual(new Set(tb.rows.map(remoteKey)));
  });
});

describe('remoteStatus', () => {
  it('shows a translated word and a percent only while the service works', () => {
    expect(remoteStatus('error', 100)).toEqual({ label: { key: 'Lỗi trên dịch vụ', args: [] }, percent: null, tone: 'danger' });
    expect(remoteStatus('downloaded', 100)).toEqual({ label: { key: 'Sẵn sàng', args: [] }, percent: null, tone: 'success' });
    expect(remoteStatus('downloading', 42.7)).toEqual({ label: { key: 'Dịch vụ đang tải', args: [] }, percent: '42%', tone: 'info' });
    expect(remoteStatus('queued', 0).percent).toBeNull();
    expect(remoteStatus('some_new_state', 10)).toEqual({ label: { key: 'some new state', args: [] }, percent: null, tone: '' });
  });
});
