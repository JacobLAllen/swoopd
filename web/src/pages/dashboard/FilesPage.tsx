import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { useSearchParams } from 'react-router-dom';
import { CheckSquare, LayoutGrid, List, Search, Trash2, UploadCloud, X } from 'lucide-react';
import { PageHead } from './PageHead';
import { useDashboard } from './DashboardContext';
import { FileCard, FileListRow } from './FileBits';
import { Modal, ConfirmDialog } from '../../components/Modal';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import { HeroCanvas } from '../../three/scenes';
import {
  ApiError,
  bulkFiles,
  deleteFile,
  listFiles,
  listFolders,
  listTags,
  updateFile,
  type FileItem,
  type FileList,
  type FileUpdate,
  type Folder,
  type Tag,
} from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { EXPIRY_OPTIONS, expiryLabel, parsePositiveInt } from '../../lib/format';
import type { BulkAction } from '../../api';

const PAGE_SIZE = 24;

const TYPE_OPTIONS = [
  { value: 'image', label: 'Images' },
  { value: 'video', label: 'Video' },
  { value: 'audio', label: 'Audio' },
  { value: 'document', label: 'Documents' },
  { value: 'archive', label: 'Archives' },
  { value: 'other', label: 'Other' },
];

const SORT_OPTIONS = [
  { value: 'newest', label: 'Newest first' },
  { value: 'oldest', label: 'Oldest first' },
  { value: 'largest', label: 'Largest first' },
  { value: 'smallest', label: 'Smallest first' },
  { value: 'views', label: 'Most viewed' },
  { value: 'name', label: 'Name A–Z' },
];

interface EditDialogProps {
  file: FileItem | null;
  folders: Folder[];
  tags: Tag[];
  onClose: () => void;
  onSaved: (file: FileItem) => void;
}

function EditFileDialog({ file, folders, tags, onClose, onSaved }: EditDialogProps) {
  const [name, setName] = useState('');
  const [folder, setFolder] = useState('');
  const [expiry, setExpiry] = useState('keep');
  const [password, setPassword] = useState('');
  const [removePassword, setRemovePassword] = useState(false);
  const [maxViews, setMaxViews] = useState('');
  const [removeMaxViews, setRemoveMaxViews] = useState(false);
  const [tagIds, setTagIds] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!file) return;
    setName(file.originalName);
    setFolder(file.folderId ?? '');
    setExpiry('keep');
    setPassword('');
    setRemovePassword(false);
    setMaxViews(file.maxViews ? String(file.maxViews) : '');
    setRemoveMaxViews(false);
    setTagIds(file.tags.map((tag) => tag.id));
    setError(null);
    setBusy(false);
  }, [file]);

  if (!file) return null;

  const toggleTag = (id: string) =>
    setTagIds((list) => (list.includes(id) ? list.filter((item) => item !== id) : [...list, id]));

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError('Enter a file name.');
      return;
    }
    const payload: FileUpdate = {};
    if (trimmed !== file.originalName) payload.originalName = trimmed;
    if (folder !== (file.folderId ?? '')) {
      if (folder) payload.folderId = folder;
      else payload.clearFolder = true;
    }
    if (expiry === 'never') {
      if (file.expiresAt) payload.clearExpiry = true;
    } else if (expiry !== 'keep') {
      payload.expiresIn = expiry;
    }
    if (removePassword) {
      if (file.passwordProtected) payload.clearPassword = true;
    } else if (password.trim()) {
      payload.password = password;
    }
    if (removeMaxViews) {
      if (file.maxViews) payload.clearMaxViews = true;
    } else {
      const current = file.maxViews ? String(file.maxViews) : '';
      if (maxViews.trim() !== current) {
        const parsed = parsePositiveInt(maxViews);
        if (maxViews.trim() && (parsed === null || parsed === undefined)) {
          setError('Max views must be a whole number of 1 or more.');
          return;
        }
        if (parsed) payload.maxViews = parsed;
        else if (file.maxViews) payload.clearMaxViews = true;
      }
    }
    const before = file.tags.map((tag) => tag.id).sort().join(',');
    if ([...tagIds].sort().join(',') !== before) payload.tagIds = tagIds;
    if (Object.keys(payload).length === 0) {
      onClose();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const updated = await updateFile(file.id, payload);
      onSaved(updated);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not update the file. Try again.');
      setBusy(false);
    }
  };

  return (
    <Modal
      open={file !== null}
      onClose={() => {
        if (!busy) onClose();
      }}
      title="Edit file"
      description={file.name}
      size="md"
      footer={
        <>
          <button type="button" className="btn btn-ghost" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" form="edit-file-form" className="btn btn-primary" disabled={busy}>
            {busy ? <Spinner size={16} /> : null}
            {busy ? 'Saving…' : 'Save changes'}
          </button>
        </>
      }
    >
      <form id="edit-file-form" className="form" onSubmit={onSubmit} noValidate>
        <div className="field">
          <label htmlFor="edit-file-name">Display name</label>
          <input
            id="edit-file-name"
            className="input"
            value={name}
            maxLength={180}
            onChange={(event) => setName(event.target.value)}
            data-autofocus
            required
          />
          <p className="hint">
            The share link stays the same: <span className="mono">/u/{file.name}</span>
          </p>
        </div>

        <div className="form-row">
          <div className="field">
            <label htmlFor="edit-file-folder">Folder</label>
            <select
              id="edit-file-folder"
              className="input"
              value={folder}
              onChange={(event) => setFolder(event.target.value)}
            >
              <option value="">No folder</option>
              {folders.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </div>
          <div className="field">
            <label htmlFor="edit-file-expiry">Expiry</label>
            <select
              id="edit-file-expiry"
              className="input"
              value={expiry}
              onChange={(event) => setExpiry(event.target.value)}
            >
              <option value="keep">
                Keep current ({file.expiresAt ? expiryLabel(file.expiresAt) : 'Never'})
              </option>
              <option value="never">Never expires</option>
              {EXPIRY_OPTIONS.filter((option) => option.value !== 'never').map((option) => (
                <option key={option.value} value={option.value}>
                  In {option.label}
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="form-row">
          <div className="field">
            <label htmlFor="edit-file-password">Password</label>
            <input
              id="edit-file-password"
              className="input"
              type="password"
              autoComplete="new-password"
              placeholder={file.passwordProtected ? 'Set a new password' : 'No password'}
              value={password}
              onChange={(event) => {
                setPassword(event.target.value);
                if (event.target.value) setRemovePassword(false);
              }}
              disabled={removePassword}
            />
            {file.passwordProtected ? (
              <label className="check">
                <input
                  type="checkbox"
                  checked={removePassword}
                  onChange={(event) => setRemovePassword(event.target.checked)}
                />
                Remove the password
              </label>
            ) : (
              <p className="hint">Visitors must enter it before they see the file.</p>
            )}
          </div>
          <div className="field">
            <label htmlFor="edit-file-maxviews">Max views</label>
            <input
              id="edit-file-maxviews"
              className="input"
              inputMode="numeric"
              placeholder="No limit"
              value={maxViews}
              onChange={(event) => {
                setMaxViews(event.target.value.replace(/[^\d]/g, ''));
                setRemoveMaxViews(false);
              }}
              disabled={removeMaxViews}
            />
            {file.maxViews ? (
              <label className="check">
                <input
                  type="checkbox"
                  checked={removeMaxViews}
                  onChange={(event) => setRemoveMaxViews(event.target.checked)}
                />
                Remove the limit ({file.views} of {file.maxViews} views so far)
              </label>
            ) : (
              <p className="hint">Leave empty for unlimited views.</p>
            )}
          </div>
        </div>

        {tags.length > 0 && (
          <fieldset className="field tag-fieldset">
            <legend>Tags</legend>
            <div className="chip-row">
              {tags.map((tag) => (
                <button
                  key={tag.id}
                  type="button"
                  className="pick-chip"
                  aria-pressed={tagIds.includes(tag.id)}
                  onClick={() => toggleTag(tag.id)}
                >
                  <span className="tag-dot" style={{ background: tag.color }} aria-hidden="true" />
                  {tag.name}
                </button>
              ))}
            </div>
          </fieldset>
        )}

        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
      </form>
    </Modal>
  );
}

export function FilesPage() {
  useTitle('Files');
  const { openUpload, dataVersion, refreshUser, notifyDataChanged } = useDashboard();
  const { notify } = useToast();
  const { user } = useAuth();
  const [searchParams, setSearchParams] = useSearchParams();

  const q = searchParams.get('q') ?? '';
  const folderParam = searchParams.get('folder') ?? 'all';
  const tagParam = searchParams.get('tag') ?? 'all';
  const typeParam = searchParams.get('type') ?? 'all';
  const sortParam = searchParams.get('sort') ?? 'newest';
  const pageParam = Math.max(1, Number(searchParams.get('page') ?? '1') || 1);
  const view = searchParams.get('view') === 'list' ? 'list' : 'grid';

  const [searchText, setSearchText] = useState(q);
  const [data, setData] = useState<FileList | null>(null);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [editing, setEditing] = useState<FileItem | null>(null);
  const [deleting, setDeleting] = useState<FileItem | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [selectMode, setSelectMode] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [bulkFolder, setBulkFolder] = useState('');
  const [bulkTag, setBulkTag] = useState('');
  const [bulkBusy, setBulkBusy] = useState(false);
  const [bulkError, setBulkError] = useState<string | null>(null);
  const [confirmBulkDelete, setConfirmBulkDelete] = useState(false);

  const setParams = useCallback(
    (patch: Record<string, string | null>, resetPage = true) => {
      setSearchParams(
        (previous) => {
          const next = new URLSearchParams(previous);
          for (const [key, value] of Object.entries(patch)) {
            if (value === null || value === '') next.delete(key);
            else next.set(key, value);
          }
          if (resetPage) next.delete('page');
          return next;
        },
        { replace: true },
      );
    },
    [setSearchParams],
  );

  useEffect(() => {
    setSearchText(q);
  }, [q]);

  useEffect(() => {
    if (searchText.trim() === q) return;
    const timer = window.setTimeout(() => {
      setParams({ q: searchText.trim() || null });
    }, 300);
    return () => window.clearTimeout(timer);
  }, [searchText, q, setParams]);

  useEffect(() => {
    let alive = true;
    listFolders()
      .then((list) => alive && setFolders(list))
      .catch(() => undefined);
    listTags()
      .then((list) => alive && setTags(list))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [dataVersion, reload]);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    listFiles(
      {
        q: q || undefined,
        folder: folderParam !== 'all' ? folderParam : undefined,
        tag: tagParam !== 'all' ? tagParam : undefined,
        type: typeParam !== 'all' ? typeParam : undefined,
        sort: sortParam,
        page: pageParam,
        limit: PAGE_SIZE,
      },
      controller.signal,
    )
      .then((result) => {
        setData(result);
        setLoading(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your files.');
        setLoading(false);
      });
    return () => controller.abort();
  }, [q, folderParam, tagParam, typeParam, sortParam, pageParam, reload, dataVersion]);

  // Drop selected ids when the visible page changes or a file disappears.
  useEffect(() => {
    setSelected((previous) => previous.filter((id) => data?.files.some((file) => file.id === id)));
  }, [data]);

  useEffect(() => {
    setSelected([]);
    setBulkError(null);
  }, [q, folderParam, tagParam, typeParam, sortParam, pageParam]);

  const toggleSelectMode = () => {
    setSelectMode((value) => !value);
    setSelected([]);
    setBulkError(null);
  };

  const toggleSelected = (file: FileItem) => {
    setSelected((list) => (list.includes(file.id) ? list.filter((id) => id !== file.id) : [...list, file.id]));
  };

  const allSelected = !!data && data.files.length > 0 && data.files.every((file) => selected.includes(file.id));
  const toggleSelectAll = () => {
    if (!data) return;
    setSelected(allSelected ? [] : data.files.map((file) => file.id));
  };

  const runBulk = async (
    action: BulkAction,
    extra: { folderId?: string | null; tagIds?: string[] } = {},
  ): Promise<boolean> => {
    if (selected.length === 0 || bulkBusy) return false;
    setBulkBusy(true);
    setBulkError(null);
    try {
      const result = await bulkFiles({ ids: selected, action, ...extra });
      if (action === 'delete') {
        notify(`Deleted ${result.affected} file${result.affected === 1 ? '' : 's'}.`, 'ok');
      } else if (action === 'folder') {
        notify(`Moved ${result.affected} file${result.affected === 1 ? '' : 's'}.`, 'ok');
      } else {
        notify(
          action === 'tag'
            ? `Tag added to ${result.affected} file${result.affected === 1 ? '' : 's'}.`
            : `Tag removed from ${result.affected} file${result.affected === 1 ? '' : 's'}.`,
          'ok',
        );
      }
      return true;
    } catch (caught) {
      setBulkError(caught instanceof ApiError ? caught.message : 'Could not update the selected files. Try again.');
      return false;
    } finally {
      setBulkBusy(false);
    }
  };

  const moveSelected = async () => {
    if (!bulkFolder) return;
    const done = await runBulk('folder', { folderId: bulkFolder === 'none' ? null : bulkFolder });
    if (done) {
      setBulkFolder('');
      setSelected([]);
      reloadAll();
    }
  };

  const tagSelected = async (action: 'tag' | 'untag') => {
    if (!bulkTag) return;
    const done = await runBulk(action, { tagIds: [bulkTag] });
    if (done) {
      setBulkTag('');
      reloadAll();
    }
  };

  const confirmBulkDeleteNow = async () => {
    const done = await runBulk('delete');
    if (!done) return;
    setConfirmBulkDelete(false);
    setSelected([]);
    reloadAll();
    notifyDataChanged();
    void refreshUser();
  };

  const hasFilters =
    q !== '' || folderParam !== 'all' || tagParam !== 'all' || typeParam !== 'all' || sortParam !== 'newest';

  const clearFilters = () =>
    setParams({ q: null, folder: null, tag: null, type: null, sort: null });

  const reloadAll = () => setReload((value) => value + 1);

  const onSaved = () => {
    setEditing(null);
    notify('File updated.', 'ok');
    reloadAll();
  };

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    setDeleteError(null);
    try {
      await deleteFile(deleting.id);
      notify(`Deleted “${deleting.originalName}”.`, 'ok');
      setDeleting(null);
      setDeleteBusy(false);
      reloadAll();
      notifyDataChanged();
      void refreshUser();
    } catch (caught) {
      setDeleteError(caught instanceof ApiError ? caught.message : 'Could not delete the file. Try again.');
      setDeleteBusy(false);
    }
  };

  const dialogFolder = folderParam !== 'all' && folderParam !== 'none' ? folderParam : undefined;

  return (
    <>
      <PageHead
        title="Files"
        sub={
          data
            ? `${data.total} file${data.total === 1 ? '' : 's'}${q ? ` for “${q}”` : ''}${user?.quotaBytes ? ` · ${Math.round((user.usedBytes / user.quotaBytes) * 100)}% of quota used` : ''}`
            : 'Upload files, copy links, and set limits.'
        }
      >
        {data && data.files.length > 0 && (
          <button
            type="button"
            className={`btn btn-ghost ${selectMode ? 'is-active' : ''}`.trim()}
            aria-pressed={selectMode}
            onClick={toggleSelectMode}
          >
            {selectMode ? <X size={16} aria-hidden="true" /> : <CheckSquare size={16} aria-hidden="true" />}
            {selectMode ? 'Done' : 'Select'}
          </button>
        )}
        <button type="button" className="btn btn-primary" onClick={() => openUpload(dialogFolder)}>
          <UploadCloud size={16} aria-hidden="true" /> Upload files
        </button>
      </PageHead>

      <div className="files-toolbar" role="search" aria-label="Filter files">
        <div className="search-box">
          <Search size={16} aria-hidden="true" />
          <input
            type="search"
            aria-label="Search files by name"
            placeholder="Search by name"
            value={searchText}
            onChange={(event) => setSearchText(event.target.value)}
          />
          {searchText && (
            <button
              type="button"
              className="search-clear"
              onClick={() => {
                setSearchText('');
                setParams({ q: null });
              }}
              aria-label="Clear search"
            >
              <X size={14} aria-hidden="true" />
            </button>
          )}
        </div>

        <label className="tool-select">
          <span className="sr-only">Type</span>
          <select
            className="input"
            value={typeParam}
            onChange={(event) => setParams({ type: event.target.value === 'all' ? null : event.target.value })}
          >
            <option value="all">All types</option>
            {TYPE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>

        <label className="tool-select">
          <span className="sr-only">Folder</span>
          <select
            className="input"
            value={folderParam}
            onChange={(event) => setParams({ folder: event.target.value === 'all' ? null : event.target.value })}
          >
            <option value="all">All folders</option>
            <option value="none">No folder</option>
            {folders.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </label>

        <label className="tool-select">
          <span className="sr-only">Tag</span>
          <select
            className="input"
            value={tagParam}
            onChange={(event) => setParams({ tag: event.target.value === 'all' ? null : event.target.value })}
          >
            <option value="all">All tags</option>
            {tags.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        </label>

        <label className="tool-select">
          <span className="sr-only">Sort</span>
          <select
            className="input"
            value={sortParam}
            onChange={(event) => setParams({ sort: event.target.value === 'newest' ? null : event.target.value })}
          >
            {SORT_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>

        {hasFilters && (
          <button type="button" className="btn btn-ghost btn-sm" onClick={clearFilters}>
            Clear filters
          </button>
        )}

        <div className="view-toggle" role="group" aria-label="Layout">
          <button
            type="button"
            aria-pressed={view === 'grid'}
            aria-label="Grid view"
            onClick={() => setParams({ view: null }, false)}
          >
            <LayoutGrid size={16} aria-hidden="true" />
          </button>
          <button
            type="button"
            aria-pressed={view === 'list'}
            aria-label="List view"
            onClick={() => setParams({ view: 'list' }, false)}
          >
            <List size={16} aria-hidden="true" />
          </button>
        </div>
      </div>

      {error && <ErrorBanner message={error} onRetry={reloadAll} />}

      {selectMode && data && data.files.length > 0 && (
        <div className="bulk-bar" role="region" aria-label="Bulk actions">
          <div className="bulk-bar-head">
            <span className="bulk-count">{selected.length} selected</span>
            <button type="button" className="btn btn-ghost btn-sm" onClick={toggleSelectAll}>
              {allSelected ? 'Clear selection' : 'Select all'}
            </button>
            {bulkBusy && <Spinner size={16} />}
          </div>
          <div className="bulk-bar-actions">
            <div className="bulk-group">
              <label className="bulk-control">
                <span className="sr-only">Folder</span>
                <select
                  className="input"
                  value={bulkFolder}
                  onChange={(event) => setBulkFolder(event.target.value)}
                  disabled={bulkBusy || selected.length === 0}
                >
                  <option value="">Move to…</option>
                  <option value="none">No folder</option>
                  {folders.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void moveSelected()}
                disabled={bulkBusy || selected.length === 0 || !bulkFolder}
              >
                Move
              </button>
            </div>
            <div className="bulk-group">
              <label className="bulk-control">
                <span className="sr-only">Tag</span>
                <select
                  className="input"
                  value={bulkTag}
                  onChange={(event) => setBulkTag(event.target.value)}
                  disabled={bulkBusy || selected.length === 0 || tags.length === 0}
                >
                  <option value="">Tag…</option>
                  {tags.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </label>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void tagSelected('tag')}
                disabled={bulkBusy || selected.length === 0 || !bulkTag}
              >
                Add tag
              </button>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void tagSelected('untag')}
                disabled={bulkBusy || selected.length === 0 || !bulkTag}
              >
                Remove tag
              </button>
            </div>
            <button
              type="button"
              className="btn btn-danger btn-sm"
              onClick={() => {
                setBulkError(null);
                setConfirmBulkDelete(true);
              }}
              disabled={bulkBusy || selected.length === 0}
            >
              <Trash2 size={14} aria-hidden="true" /> Delete
            </button>
          </div>
          {bulkError && !confirmBulkDelete && (
            <p className="form-error bulk-error" role="alert">
              {bulkError}
            </p>
          )}
        </div>
      )}

      {!data && loading && <LoadingBlock label="Loading files…" />}

      {data && (
        <div className={`files-region ${loading ? 'is-loading' : ''}`.trim()} aria-busy={loading}>
          {data.files.length === 0 ? (
            hasFilters ? (
              <div className="empty-panel">
                <h2>No files match these filters.</h2>
                <p>Try a different search, or clear the filters to see everything.</p>
                <button type="button" className="btn btn-ghost" onClick={clearFilters}>
                  Clear filters
                </button>
              </div>
            ) : (
              <div className="empty-rich">
                <div className="empty-stage" aria-hidden="true">
                  <span className="empty-sun" />
                  <HeroCanvas variant="auth" />
                </div>
                <div className="empty-copy">
                  <h2>No files yet.</h2>
                  <p>Upload your first file. You get a share link as soon as the upload finishes.</p>
                  <button type="button" className="btn btn-primary" onClick={() => openUpload()}>
                    <UploadCloud size={16} aria-hidden="true" /> Upload files
                  </button>
                </div>
              </div>
            )
          ) : view === 'grid' ? (
            <div className="file-grid">
              {data.files.map((file) => (
                <FileCard
                  key={file.id}
                  file={file}
                  onEdit={setEditing}
                  onDelete={(item) => {
                    setDeleteError(null);
                    setDeleting(item);
                  }}
                  selectable={selectMode}
                  selected={selected.includes(file.id)}
                  onSelectToggle={toggleSelected}
                />
              ))}
            </div>
          ) : (
            <div className="file-list">
              {data.files.map((file) => (
                <FileListRow
                  key={file.id}
                  file={file}
                  onEdit={setEditing}
                  onDelete={(item) => {
                    setDeleteError(null);
                    setDeleting(item);
                  }}
                  selectable={selectMode}
                  selected={selected.includes(file.id)}
                  onSelectToggle={toggleSelected}
                />
              ))}
            </div>
          )}

          {data.totalPages > 1 && (
            <nav className="pagination" aria-label="Pages">
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                disabled={pageParam <= 1}
                onClick={() => setParams({ page: pageParam > 2 ? String(pageParam - 1) : null }, false)}
              >
                Previous
              </button>
              <span className="pagination-info">
                Page {data.page} of {data.totalPages}
              </span>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                disabled={pageParam >= data.totalPages}
                onClick={() => setParams({ page: String(pageParam + 1) }, false)}
              >
                Next
              </button>
            </nav>
          )}
        </div>
      )}

      <EditFileDialog
        file={editing}
        folders={folders}
        tags={tags}
        onClose={() => setEditing(null)}
        onSaved={onSaved}
      />

      <ConfirmDialog
        open={deleting !== null}
        title="Delete this file?"
        message={
          deleting ? (
            <>
              <strong>{deleting.originalName}</strong> will be removed from disk and its public link will stop
              working at once. This cannot be undone.
            </>
          ) : null
        }
        confirmLabel="Delete file"
        busyLabel="Deleting…"
        busy={deleteBusy}
        error={deleteError}
        onConfirm={confirmDelete}
        onClose={() => {
          setDeleting(null);
          setDeleteError(null);
        }}
      />

      <ConfirmDialog
        open={confirmBulkDelete}
        title="Delete the selected files?"
        message={
          <>
            <strong>
              {selected.length} file{selected.length === 1 ? '' : 's'}
            </strong>{' '}
            will be removed from disk and their public links will stop working at once. This cannot be undone.
          </>
        }
        confirmLabel={`Delete ${selected.length} file${selected.length === 1 ? '' : 's'}`}
        busyLabel="Deleting…"
        busy={bulkBusy}
        error={confirmBulkDelete ? bulkError : null}
        onConfirm={() => void confirmBulkDeleteNow()}
        onClose={() => {
          if (bulkBusy) return;
          setConfirmBulkDelete(false);
          setBulkError(null);
        }}
      />
    </>
  );
}
