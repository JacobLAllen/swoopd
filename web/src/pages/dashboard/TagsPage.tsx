import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { Pencil, Plus, Tag as TagIcon, Trash2 } from 'lucide-react';
import { PageHead } from './PageHead';
import { useDashboard } from './DashboardContext';
import { NameColorDialog } from './CollectionBits';
import { ConfirmDialog } from '../../components/Modal';
import { ErrorBanner, LoadingBlock } from '../../components/Bits';
import { HeroCanvas } from '../../three/scenes';
import {
  ApiError,
  createTag,
  deleteTag,
  listTags,
  updateTag,
  type Tag,
} from '../../api';
import { useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';

type DialogState = { mode: 'create' } | { mode: 'edit'; tag: Tag } | null;

export function TagsPage() {
  useTitle('Tags');
  const { dataVersion, notifyDataChanged } = useDashboard();
  const { notify } = useToast();
  const [tags, setTags] = useState<Tag[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [dialog, setDialog] = useState<DialogState>(null);
  const [deleting, setDeleting] = useState<Tag | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const load = useCallback(() => setReload((value) => value + 1), []);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    listTags(controller.signal)
      .then((list) => {
        setTags(list);
        setLoading(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your tags.');
        setLoading(false);
      });
    return () => controller.abort();
  }, [reload, dataVersion]);

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    setDeleteError(null);
    try {
      await deleteTag(deleting.id);
      notify(`Deleted tag “${deleting.name}”. The files stay.`, 'ok');
      setDeleting(null);
      setDeleteBusy(false);
      load();
      notifyDataChanged();
    } catch (caught) {
      setDeleteError(caught instanceof ApiError ? caught.message : 'Could not delete the tag. Try again.');
      setDeleteBusy(false);
    }
  };

  const count = tags?.length ?? 0;

  return (
    <>
      <PageHead
        title="Tags"
        sub={
          tags
            ? `${count} tag${count === 1 ? '' : 's'} · Label files across folders, then filter by tag.`
            : 'Label files across folders, then filter by tag.'
        }
      >
        <button type="button" className="btn btn-primary" onClick={() => setDialog({ mode: 'create' })}>
          <Plus size={16} aria-hidden="true" /> New tag
        </button>
      </PageHead>

      {error && <ErrorBanner message={error} onRetry={load} />}
      {!tags && loading && <LoadingBlock label="Loading tags…" />}

      {tags && tags.length === 0 && (
        <div className="empty-rich">
          <div className="empty-stage" aria-hidden="true">
            <span className="empty-sun" />
            <HeroCanvas variant="auth" />
          </div>
          <div className="empty-copy">
            <h2>No tags yet.</h2>
            <p>Add a tag like “client” or “final”, then put it on files from the edit dialog or the uploader.</p>
            <button type="button" className="btn btn-primary" onClick={() => setDialog({ mode: 'create' })}>
              <Plus size={16} aria-hidden="true" /> New tag
            </button>
          </div>
        </div>
      )}

      {tags && tags.length > 0 && (
        <ul className="tag-list" aria-busy={loading}>
          {tags.map((tag) => (
            <li key={tag.id} className="tag-row">
              <span className="tag-swatch" style={{ background: tag.color }} aria-hidden="true">
                <TagIcon size={15} />
              </span>
              <div className="tag-row-text">
                <h2>{tag.name}</h2>
                <p>
                  {tag.fileCount ?? 0} file{(tag.fileCount ?? 0) === 1 ? '' : 's'}
                </p>
              </div>
              <Link to={`/dashboard/files?tag=${encodeURIComponent(tag.id)}`} className="text-link tag-row-link">
                View files
              </Link>
              <span className="tag-row-actions">
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setDialog({ mode: 'edit', tag })}
                  title="Edit tag"
                  aria-label={`Edit tag ${tag.name}`}
                >
                  <Pencil size={16} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="icon-btn icon-btn-danger"
                  onClick={() => {
                    setDeleteError(null);
                    setDeleting(tag);
                  }}
                  title="Delete tag"
                  aria-label={`Delete tag ${tag.name}`}
                >
                  <Trash2 size={16} aria-hidden="true" />
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}

      <NameColorDialog
        key={dialog ? (dialog.mode === 'edit' ? `edit-${dialog.tag.id}` : 'create') : 'closed'}
        open={dialog !== null}
        title={dialog?.mode === 'edit' ? 'Edit tag' : 'New tag'}
        description={
          dialog?.mode === 'edit'
            ? `The tag is on ${dialog.tag.fileCount ?? 0} file${(dialog.tag.fileCount ?? 0) === 1 ? '' : 's'}.`
            : 'Tag names can be up to 24 characters.'
        }
        nameLabel="Tag name"
        namePlaceholder="e.g. client-work"
        nameMax={24}
        initialName={dialog?.mode === 'edit' ? dialog.tag.name : ''}
        initialColor={dialog?.mode === 'edit' ? dialog.tag.color : '#ff6a35'}
        submitLabel={dialog?.mode === 'edit' ? 'Save tag' : 'Create tag'}
        onClose={() => setDialog(null)}
        onSubmit={async (body) => {
          if (dialog?.mode === 'edit') {
            await updateTag(dialog.tag.id, body);
            notify('Tag updated.', 'ok');
          } else {
            await createTag(body);
            notify(`Tag “${body.name}” created.`, 'ok');
          }
          setDialog(null);
          load();
          notifyDataChanged();
        }}
      />

      <ConfirmDialog
        open={deleting !== null}
        title="Delete this tag?"
        message={
          deleting ? (
            <>
              <strong>{deleting.name}</strong> will be removed from {deleting.fileCount ?? 0} file
              {(deleting.fileCount ?? 0) === 1 ? '' : 's'}. The files stay in your library.
            </>
          ) : null
        }
        confirmLabel="Delete tag"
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
