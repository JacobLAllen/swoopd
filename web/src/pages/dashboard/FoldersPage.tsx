import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { Folder as FolderIcon, Pencil, Plus, Trash2 } from 'lucide-react';
import { PageHead } from './PageHead';
import { useDashboard } from './DashboardContext';
import { NameColorDialog } from './CollectionBits';
import { ConfirmDialog } from '../../components/Modal';
import { ErrorBanner, LoadingBlock } from '../../components/Bits';
import { HeroCanvas } from '../../three/scenes';
import {
  ApiError,
  createFolder,
  deleteFolder,
  listFolders,
  updateFolder,
  type Folder,
} from '../../api';
import { useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { formatBytes } from '../../lib/format';

type DialogState = { mode: 'create' } | { mode: 'edit'; folder: Folder } | null;

export function FoldersPage() {
  useTitle('Folders');
  const { dataVersion, notifyDataChanged } = useDashboard();
  const { notify } = useToast();
  const [folders, setFolders] = useState<Folder[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [dialog, setDialog] = useState<DialogState>(null);
  const [deleting, setDeleting] = useState<Folder | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const load = useCallback(() => setReload((value) => value + 1), []);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    listFolders(controller.signal)
      .then((list) => {
        setFolders(list);
        setLoading(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your folders.');
        setLoading(false);
      });
    return () => controller.abort();
  }, [reload, dataVersion]);

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    setDeleteError(null);
    try {
      await deleteFolder(deleting.id);
      notify(`Deleted folder “${deleting.name}”. Its files stay in your library.`, 'ok');
      setDeleting(null);
      setDeleteBusy(false);
      load();
      notifyDataChanged();
    } catch (caught) {
      setDeleteError(caught instanceof ApiError ? caught.message : 'Could not delete the folder. Try again.');
      setDeleteBusy(false);
    }
  };

  const count = folders?.length ?? 0;

  return (
    <>
      <PageHead
        title="Folders"
        sub={
          folders
            ? `${count} folder${count === 1 ? '' : 's'} · Group files with a color that is easy to spot.`
            : 'Group files with a color that is easy to spot.'
        }
      >
        <button type="button" className="btn btn-primary" onClick={() => setDialog({ mode: 'create' })}>
          <Plus size={16} aria-hidden="true" /> New folder
        </button>
      </PageHead>

      {error && <ErrorBanner message={error} onRetry={load} />}
      {!folders && loading && <LoadingBlock label="Loading folders…" />}

      {folders && folders.length === 0 && (
        <div className="empty-rich">
          <div className="empty-stage" aria-hidden="true">
            <span className="empty-sun" />
            <HeroCanvas variant="auth" />
          </div>
          <div className="empty-copy">
            <h2>No folders yet.</h2>
            <p>Make a folder for a project, a client, or a kind of file. You can filter your files by folder.</p>
            <button type="button" className="btn btn-primary" onClick={() => setDialog({ mode: 'create' })}>
              <Plus size={16} aria-hidden="true" /> New folder
            </button>
          </div>
        </div>
      )}

      {folders && folders.length > 0 && (
        <div className="folder-grid" aria-busy={loading}>
          {folders.map((folder) => (
            <article key={folder.id} className="folder-card" style={{ ['--folder-color' as string]: folder.color }}>
              <div className="folder-card-top">
                <span className="folder-glyph" aria-hidden="true">
                  <FolderIcon size={22} />
                </span>
                <div className="folder-card-text">
                  <h2>{folder.name}</h2>
                  <p>
                    {folder.fileCount} file{folder.fileCount === 1 ? '' : 's'} · {formatBytes(folder.totalBytes)}
                  </p>
                </div>
              </div>
              <div className="folder-card-foot">
                <Link to={`/dashboard/files?folder=${encodeURIComponent(folder.id)}`} className="text-link">
                  View files
                </Link>
                <span className="folder-card-actions">
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => setDialog({ mode: 'edit', folder })}
                    title="Edit folder"
                    aria-label={`Edit folder ${folder.name}`}
                  >
                    <Pencil size={16} aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    className="icon-btn icon-btn-danger"
                    onClick={() => {
                      setDeleteError(null);
                      setDeleting(folder);
                    }}
                    title="Delete folder"
                    aria-label={`Delete folder ${folder.name}`}
                  >
                    <Trash2 size={16} aria-hidden="true" />
                  </button>
                </span>
              </div>
            </article>
          ))}
        </div>
      )}

      <NameColorDialog
        key={dialog ? (dialog.mode === 'edit' ? `edit-${dialog.folder.id}` : 'create') : 'closed'}
        open={dialog !== null}
        title={dialog?.mode === 'edit' ? 'Edit folder' : 'New folder'}
        description={
          dialog?.mode === 'edit'
            ? `Public links do not change. Files in “${dialog.folder.name}” keep their folder.`
            : 'Folder names can be up to 60 characters.'
        }
        nameLabel="Folder name"
        namePlaceholder="e.g. Launch week"
        nameMax={60}
        initialName={dialog?.mode === 'edit' ? dialog.folder.name : ''}
        initialColor={dialog?.mode === 'edit' ? dialog.folder.color : '#ff6a35'}
        submitLabel={dialog?.mode === 'edit' ? 'Save folder' : 'Create folder'}
        onClose={() => setDialog(null)}
        onSubmit={async (body) => {
          if (dialog?.mode === 'edit') {
            await updateFolder(dialog.folder.id, body);
            notify('Folder updated.', 'ok');
          } else {
            await createFolder(body);
            notify(`Folder “${body.name}” created.`, 'ok');
          }
          setDialog(null);
          load();
          notifyDataChanged();
        }}
      />

      <ConfirmDialog
        open={deleting !== null}
        title="Delete this folder?"
        message={
          deleting ? (
            <>
              <strong>{deleting.name}</strong> will be removed. Its {deleting.fileCount} file
              {deleting.fileCount === 1 ? '' : 's'} stay in your library under “No folder”, and their links keep
              working.
            </>
          ) : null
        }
        confirmLabel="Delete folder"
        busyLabel="Deleting…"
        busy={deleteBusy}
        error={deleteError}
        onConfirm={confirmDelete}
        onClose={() => {
          setDeleting(null);
          setDeleteError(null);
        }}
      />
    </>
  );
}
