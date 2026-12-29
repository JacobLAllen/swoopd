import { useCallback, useEffect, useState, type FormEvent } from 'react';
import {
  Clock,
  ExternalLink,
  Link2,
  Lock,
  MousePointerClick,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react';
import { PageHead } from './PageHead';
import { useDashboard } from './DashboardContext';
import { Modal, ConfirmDialog } from '../../components/Modal';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import { CopyButton } from '../../components/CopyButton';
import { HeroCanvas } from '../../three/scenes';
import {
  ApiError,
  createUrl,
  deleteUrl,
  listUrls,
  updateUrl,
  type UrlCreate,
  type UrlItem,
  type UrlUpdate,
} from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { EXPIRY_OPTIONS, expiryLabel, formatDate, parseDate, shortDestination } from '../../lib/format';
import { validateDestination } from '../../lib/validate';

const RESERVED = new Set([
  'api',
  'u',
  'raw',
  'go',
  'dashboard',
  'login',
  'setup',
  'register',
  'folder',
  'assets',
  'healthcheck',
  'files',
  'folders',
  'links',
  'tags',
  'users',
  'settings',
  'docs',
]);

function isExpired(url: UrlItem): boolean {
  const date = parseDate(url.expiresAt);
  return !!date && date.getTime() <= Date.now();
}

interface LinkDialogProps {
  open: boolean;
  url: UrlItem | null;
  onClose: () => void;
  onSaved: (url: UrlItem, created: boolean) => void;
}

function LinkDialog({ open, url, onClose, onSaved }: LinkDialogProps) {
  const editing = url !== null;
  const [destination, setDestination] = useState('');
  const [vanity, setVanity] = useState('');
  const [expiry, setExpiry] = useState('never');
  const [maxViews, setMaxViews] = useState('');
  const [password, setPassword] = useState('');
  const [removePassword, setRemovePassword] = useState(false);
  const [enabled, setEnabled] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    setDestination(url?.destination ?? '');
    setVanity(url?.code ?? '');
    setExpiry(url?.expiresAt ? 'keep' : 'never');
    setMaxViews(url?.maxViews ? String(url.maxViews) : '');
    setPassword('');
    setRemovePassword(false);
    setEnabled(url?.enabled ?? true);
    setError(null);
    setBusy(false);
  }, [open, url]);

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const targetError = validateDestination(destination);
    if (targetError) {
      setError(targetError);
      return;
    }
    const code = vanity.trim();
    if (code) {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(code)) {
        setError('Short code can use letters, numbers, dashes, and underscores (max 64).');
        return;
      }
      if (RESERVED.has(code.toLowerCase())) {
        setError('That short code is reserved. Pick another one.');
        return;
      }
    }
    let views: number | undefined | null;
    if (maxViews.trim()) {
      if (!/^\d+$/.test(maxViews.trim()) || Number(maxViews) < 1) {
        setError('Max clicks must be a whole number of 1 or more.');
        return;
      }
      views = Number(maxViews);
    }
    setBusy(true);
    setError(null);
    try {
      if (!editing) {
        const body: UrlCreate = { destination: destination.trim() };
        if (code) body.vanity = code;
        if (expiry !== 'never') body.expiresIn = expiry;
        if (views) body.maxViews = views;
        if (password.trim()) body.password = password;
        const created = await createUrl(body);
        onSaved(created, true);
      } else {
        const body: UrlUpdate = {};
        if (destination.trim() !== url.destination) body.destination = destination.trim();
        if (code && code !== url.code) body.vanity = code;
        if (enabled !== url.enabled) body.enabled = enabled;
        if (removePassword) {
          if (url.passwordProtected) body.clearPassword = true;
        } else if (password.trim()) {
          body.password = password;
        }
        const before = url.maxViews ? String(url.maxViews) : '';
        if (maxViews.trim() !== before) {
          if (maxViews.trim()) body.maxViews = views ?? undefined;
          else if (url.maxViews) body.clearMaxViews = true;
        }
        if (expiry === 'never') {
          if (url.expiresAt) body.clearExpiry = true;
        } else if (expiry !== 'keep') {
          body.expiresIn = expiry;
        }
        if (Object.keys(body).length === 0) {
          onClose();
          return;
        }
        const updated = await updateUrl(url.id, body);
        onSaved(updated, false);
      }
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save the short link. Try again.');
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!busy) onClose();
      }}
      title={editing ? 'Edit short link' : 'New short link'}
      description={
        editing ? (
          <>
            Public link: <span className="mono">/go/{url.code}</span>
          </>
        ) : (
          'A short address on Swoopd that redirects to any http:// or https:// URL.'
        )
      }
      footer={
        <>
          <button type="button" className="btn btn-ghost" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" form="link-form" className="btn btn-primary" disabled={busy}>
            {busy ? <Spinner size={16} /> : null}
            {busy ? 'Saving…' : editing ? 'Save changes' : 'Create link'}
          </button>
        </>
      }
    >
      <form id="link-form" className="form" onSubmit={onSubmit} noValidate>
        <div className="field">
          <label htmlFor="link-destination">Destination URL</label>
          <input
            id="link-destination"
            className="input"
            type="url"
            inputMode="url"
            placeholder="https://example.com/page"
            value={destination}
            onChange={(event) => setDestination(event.target.value)}
            data-autofocus
            required
          />
        </div>
        <div className="field">
          <label htmlFor="link-vanity">Short code</label>
          <input
            id="link-vanity"
            className="input mono"
            placeholder="Leave empty for a random code"
            maxLength={64}
            autoCapitalize="none"
            spellCheck={false}
            value={vanity}
            onChange={(event) => setVanity(event.target.value)}
          />
          <p className="hint">
            Letters, numbers, dashes, and underscores. Your link becomes <span className="mono">/go/{vanity.trim() || 'code'}</span>.
          </p>
        </div>
        <div className="form-row">
          <div className="field">
            <label htmlFor="link-expiry">Expiry</label>
            <select
              id="link-expiry"
              className="input"
              value={expiry}
              onChange={(event) => setExpiry(event.target.value)}
            >
              {editing && (
                <option value="keep">
                  Keep current ({url.expiresAt ? expiryLabel(url.expiresAt) : 'Never'})
                </option>
              )}
              <option value="never">Never expires</option>
              {EXPIRY_OPTIONS.filter((option) => option.value !== 'never').map((option) => (
                <option key={option.value} value={option.value}>
                  In {option.label}
                </option>
              ))}
            </select>
          </div>
          <div className="field">
            <label htmlFor="link-maxviews">Click limit</label>
            <input
              id="link-maxviews"
              className="input"
              inputMode="numeric"
              placeholder="No limit"
              value={maxViews}
              onChange={(event) => setMaxViews(event.target.value.replace(/[^\d]/g, ''))}
            />
          </div>
        </div>
        <div className="field">
          <label htmlFor="link-password">Password</label>
          <input
            id="link-password"
            className="input"
            type="password"
            autoComplete="new-password"
            placeholder={url?.passwordProtected ? 'Set a new password' : 'No password'}
            value={password}
            onChange={(event) => {
              setPassword(event.target.value);
              if (event.target.value) setRemovePassword(false);
            }}
            disabled={removePassword}
          />
          {editing && url.passwordProtected && (
            <label className="check">
              <input
                type="checkbox"
                checked={removePassword}
                onChange={(event) => setRemovePassword(event.target.checked)}
              />
              Remove the password
            </label>
          )}
        </div>
        {editing && (
          <label className="check">
            <input
              type="checkbox"
              checked={enabled}
              onChange={(event) => setEnabled(event.target.checked)}
            />
            Link is enabled (turn off to pause it and return HTTP 410)
          </label>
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

export function LinksPage() {
  useTitle('Links');
  const { dataVersion, notifyDataChanged } = useDashboard();
  const { notify } = useToast();
  const { refreshUser } = useAuth();
  const [urls, setUrls] = useState<UrlItem[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<UrlItem | null>(null);
  const [deleting, setDeleting] = useState<UrlItem | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [toggling, setToggling] = useState<string | null>(null);

  const load = useCallback(() => setReload((value) => value + 1), []);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    listUrls(controller.signal)
      .then((list) => {
        setUrls(list);
        setLoading(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your links.');
        setLoading(false);
      });
    return () => controller.abort();
  }, [reload, dataVersion]);

  const onSaved = (url: UrlItem, created: boolean) => {
    setDialogOpen(false);
    setEditing(null);
    notify(created ? `Short link /go/${url.code} created.` : 'Short link updated.', 'ok');
    load();
    notifyDataChanged();
  };

  const toggleEnabled = async (url: UrlItem) => {
    setToggling(url.id);
    try {
      await updateUrl(url.id, { enabled: !url.enabled });
      load();
    } catch (caught) {
      notify(caught instanceof ApiError ? caught.message : 'Could not change the link.', 'error');
    } finally {
      setToggling(null);
    }
  };

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    setDeleteError(null);
    try {
      await deleteUrl(deleting.id);
      notify(`Deleted /go/${deleting.code}.`, 'ok');
      setDeleting(null);
      setDeleteBusy(false);
      load();
      void refreshUser();
    } catch (caught) {
      setDeleteError(caught instanceof ApiError ? caught.message : 'Could not delete the link. Try again.');
      setDeleteBusy(false);
    }
  };

  const count = urls?.length ?? 0;

  return (
    <>
      <PageHead
        title="Links"
        sub={
          urls
            ? `${count} short link${count === 1 ? '' : 's'} · /go/{code} redirects with click counts, limits, and passwords.`
            : 'Short addresses that redirect to any URL.'
        }
      >
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => {
            setEditing(null);
            setDialogOpen(true);
          }}
        >
          <Plus size={16} aria-hidden="true" /> New link
        </button>
      </PageHead>

      {error && <ErrorBanner message={error} onRetry={load} />}
      {!urls && loading && <LoadingBlock label="Loading links…" />}

      {urls && urls.length === 0 && (
        <div className="empty-rich">
          <div className="empty-stage" aria-hidden="true">
            <span className="empty-sun" />
            <HeroCanvas variant="auth" />
          </div>
          <div className="empty-copy">
            <h2>No short links yet.</h2>
            <p>Turn a long address into a short /go/ link. Add a click limit, an expiry, or a password.</p>
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => {
                setEditing(null);
                setDialogOpen(true);
              }}
            >
              <Plus size={16} aria-hidden="true" /> Create a short link
            </button>
          </div>
        </div>
      )}

      {urls && urls.length > 0 && (
        <ul className="link-list" aria-busy={loading}>
          {urls.map((url) => {
            const expired = isExpired(url);
            const off = !url.enabled;
            return (
              <li key={url.id} className={`link-row ${off || expired ? 'is-off' : ''}`.trim()}>
                <div className="link-main">
                  <div className="link-code-row">
                    <span className="link-code mono">/go/{url.code}</span>
                    {off && <span className="badge badge-warn">Paused</span>}
                    {expired && <span className="badge badge-danger">Expired</span>}
                    {url.passwordProtected && (
                      <span className="badge badge-neutral">
                        <Lock size={11} aria-hidden="true" /> Password
                      </span>
                    )}
                    {url.expiresAt && !expired && (
                      <span className="badge badge-neutral">
                        <Clock size={11} aria-hidden="true" /> {expiryLabel(url.expiresAt)}
                      </span>
                    )}
                  </div>
                  <p className="link-dest" title={url.destination}>
                    <ExternalLink size={13} aria-hidden="true" />
                    {shortDestination(url.destination)}
                  </p>
                  <p className="link-meta">
                    Created {formatDate(url.createdAt)} ·{' '}
                    <MousePointerClick size={12} aria-hidden="true" /> {url.views}
                    {url.maxViews ? ` of ${url.maxViews}` : ''} click{url.views === 1 ? '' : 's'}
                  </p>
                </div>
                <div className="link-side">
                  <CopyButton text={url.url} label="Copy link" copiedLabel="Copied" />
                  <a
                    className="icon-btn"
                    href={url.url}
                    target="_blank"
                    rel="noreferrer noopener"
                    title="Open link"
                    aria-label={`Open /go/${url.code} in a new tab`}
                  >
                    <ExternalLink size={16} aria-hidden="true" />
                  </a>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={url.enabled}
                    aria-label={`${url.enabled ? 'Pause' : 'Enable'} /go/${url.code}`}
                    className="switch"
                    onClick={() => toggleEnabled(url)}
                    disabled={toggling === url.id}
                    title={url.enabled ? 'Pause this link' : 'Enable this link'}
                  >
                    <span />
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    onClick={() => {
                      setEditing(url);
                      setDialogOpen(true);
                    }}
                    title="Edit"
                    aria-label={`Edit /go/${url.code}`}
                  >
                    <Pencil size={16} aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    className="icon-btn icon-btn-danger"
                    onClick={() => {
                      setDeleteError(null);
                      setDeleting(url);
                    }}
                    title="Delete"
                    aria-label={`Delete /go/${url.code}`}
                  >
                    <Trash2 size={16} aria-hidden="true" />
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {(urls?.length ?? 0) > 0 && count > 0 && (
        <p className="list-foot">
          <Link2 size={14} aria-hidden="true" /> Paused links return HTTP 410 until you enable them again.
        </p>
      )}

      <LinkDialog
        open={dialogOpen}
        url={editing}
        onClose={() => {
          setDialogOpen(false);
          setEditing(null);
        }}
        onSaved={onSaved}
      />

      <ConfirmDialog
        open={deleting !== null}
        title="Delete this short link?"
        message={
          deleting ? (
            <>
              <span className="mono">/go/{deleting.code}</span> will stop redirecting at once. This cannot be
              undone.
            </>
          ) : null
        }
        confirmLabel="Delete link"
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
