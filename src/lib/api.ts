import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { AccountInfo, AddResult, CloudKind, CloudUpdate, DeleteOutcome, DeviceLogin, Draft, Job, LibraryPatch, LibraryRemoval, Marks, Msg, PikPakAccount, PikPakStatus, PikPakTrashItem, Provider, RemoteTorrent, Settings, Snapshot, StreamList, StreamSource, TorBoxAccount, UpdateInfo, User } from './types';

/** The backend rejects with `{ key, args }`; anything else (a runtime failure) becomes a plain message. */
export function toMsg(error: unknown): Msg {
  if (error && typeof error === 'object' && 'key' in error) return error as Msg;
  return { key: String(error), args: [] };
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toMsg(error);
  }
}

export const api = {
  bootstrap: () => call<Snapshot>('bootstrap'),
  updateSettings: (patch: Partial<Settings>) => call<Settings>('update_settings', { patch }),
  saveToken: (token: string) => call<Msg | null>('save_token', { token }),
  connect: (provider?: Provider) => call<User>('connect', { provider: provider ?? null }),
  libraryAdd: (text: string, providers: Provider[]) => call<AddResult>('library_add', { text, providers }),
  libraryUpdate: (patches: LibraryPatch[]) => call<void>('library_update', { patches }),
  libraryRemove: (patches: LibraryPatch[], deleteCloud: boolean, purge = false) => call<LibraryRemoval>('library_remove', { patches, deleteCloud, purge }),
  libraryReset: () => call<void>('library_reset'),
  libraryCancelInspect: () => call<void>('library_cancel_inspect'),
  /** Without keys, every unread torrent is read again. */
  libraryRetry: (keys?: { provider: Provider; sourceKey: string }[]) => call<void>('library_retry', { keys: keys ?? null }),
  libraryRefresh: () => call<Snapshot>('library_refresh'),
  queueAdd: (items: { provider: Provider; sourceKey: string; fileIds: number[]; outputDirectory?: string; force?: boolean }[]) => call<string[]>('queue_add', { items }),
  queueStart: (ids?: string[]) => call<void>('queue_start', { ids: ids ?? null }),
  queuePause: () => call<void>('queue_pause'),
  queueStop: (ids?: string[]) => call<void>('queue_stop', { ids: ids ?? null }),
  queueRemove: (ids: string[]) => call<string[]>('queue_remove', { ids }),
  queueClear: (onlyCompleted: boolean) => call<string[]>('queue_clear', { onlyCompleted }),
  torboxAccount: () => call<TorBoxAccount>('torbox_account'),
  pikpakStatus: () => call<PikPakStatus>('pikpak_status'),
  pikpakInstall: () => call<void>('pikpak_install'),
  pikpakLoginStart: () => call<DeviceLogin>('pikpak_login_start'),
  pikpakLoginPoll: (deviceCode: string) => call<boolean>('pikpak_login_poll', { deviceCode }),
  pikpakLogout: () => call<void>('pikpak_logout'),
  pikpakAccount: () => call<PikPakAccount>('pikpak_account'),
  pikpakTrash: () => call<PikPakTrashItem[]>('pikpak_trash'),
  pikpakRestore: (ids: string[]) => call<void>('pikpak_restore', { ids }),
  pikpakOpenPage: (url: string) => call<void>('pikpak_open_page', { url }),
  remoteList: (provider: Provider, kind: CloudKind = 'torrent') => call<{ account: string; torrents: RemoteTorrent[] }>('remote_list', { provider, kind }),
  remoteQueue: (items: (Pick<RemoteTorrent, 'id' | 'filename' | 'bytes' | 'progress'> & { provider: Provider; kind: CloudKind; account: string })[], directory: string) =>
    call<{ created: string[]; errors: Msg[] }>('remote_queue', { items, directory }),
  remoteDelete: (provider: Provider, ids: string[], listAccount: string, kind: CloudKind = 'torrent') => call<DeleteOutcome[]>('remote_delete', { provider, kind, ids, listAccount }),
  streamFiles: (provider: Provider, id: string, listAccount: string | null, select = false) => call<StreamList>('stream_files', { provider, id, listAccount, select }),
  streamUrl: (provider: Provider, id: string, linkIndex: number, listAccount: string | null) => call<StreamSource>('stream_url', { provider, id, linkIndex, listAccount }),
  thumbnails: () => call<Record<string, string | null>>('thumbnails'),
  thumbnailSource: (provider: Provider, sourceKey: string, fileId: number, torrentId: string | null, listAccount: string | null) =>
    call<string | null>('thumbnail_source', { provider, sourceKey, fileId, torrentId, listAccount }),
  thumbnailSave: (id: string, token: string | null, jpeg: number[] | null) => call<string | null>('thumbnail_save', { id, token, jpeg }),
  thumbnailRelease: (token: string) => call<void>('thumbnail_release', { token }),
  openExternalPlayer: (url: string, filename: string) => call<void>('open_external_player', { url, filename }),
  openFolder: (path: string) => call<void>('open_folder', { path }),
  openTokenPage: (provider: Provider) => call<void>('open_token_page', { provider }),
  checkUpdate: () => call<UpdateInfo>('check_update'),
  installUpdate: (version: string) => call<void>('install_update', { version }),
  openRelease: (url: string) => call<void>('open_release', { url })
};

export interface Events {
  'update-progress': import('./types').UpdateProgress;
  jobs: Job[];
  'jobs-removed': string[];
  'clipboard-added': number;
  draft: Draft;
  marks: Marks[];
  inspect: { running: boolean; done: number; total: number };
  status: Msg;
  account: AccountInfo;
  cloud: CloudUpdate[];
}

export async function on<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): Promise<UnlistenFn> {
  return listen<Events[K]>(event, (e) => handler(e.payload));
}
