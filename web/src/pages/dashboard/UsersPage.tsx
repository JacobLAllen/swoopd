import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { Pencil, Ticket, Trash2, UserPlus } from 'lucide-react';
import { PageHead } from './PageHead';
import { Modal, ConfirmDialog } from '../../components/Modal';
import { ConfirmIdentityDialog } from '../../components/ConfirmIdentityDialog';
import { CopyButton } from '../../components/CopyButton';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import {
  ApiError,
  createInvite,
  createUser,
  deleteInvite,
  deleteUser,
  listInvites,
  listUsers,
  updateUser,
  type InviteItem,
  type Role,
  type User,
  type UserUpdate,
} from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { formatBytes, formatDate, formatDateTime } from '../../lib/format';
import { validatePassword, validateUsername } from '../../lib/validate';

const MB = 1024 * 1024;

function accountPasswordError(value: string, username: string): string | null {
  const base = validatePassword(value);
  if (base) return base;
  const name = username.trim().toLowerCase();
  if (name.length >= 3 && value.toLowerCase().includes(name)) {
    return 'Password must not contain your username.';
  }
  return null;
}

function generatePassword(): string {
  const alphabet = 'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  const bytes = new Uint32Array(16);
  crypto.getRandomValues(bytes);
  let out = '';
  for (const value of bytes) out += alphabet[value % alphabet.length];
  return out;
}

interface UserDialogProps {
  open: boolean;
  user: User | null;
  isSelf?: boolean;
  onClose: () => void;
  onSaved: (user: User, created: boolean) => void;
}

function UserDialog({ open, user, isSelf = false, onClose, onSaved }: UserDialogProps) {
  const { user: actor } = useAuth();
  const editing = user !== null;
  const ownAccount = editing && isSelf;
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [role, setRole] = useState<Role>('user');
  const [quota, setQuota] = useState('');
  const [disable2fa, setDisable2fa] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [pendingReset, setPendingReset] = useState<UserUpdate | null>(null);

  useEffect(() => {
    if (!open) return;
    setUsername(user?.username ?? '');
    setPassword('');
    setRole(user?.role ?? 'user');
    setQuota(user?.quotaBytes ? String(Math.round((user.quotaBytes / MB) * 100) / 100) : '');
    setDisable2fa(false);
    setError(null);
    setBusy(false);
    setResetting(false);
    setPendingReset(null);
  }, [open, user]);

  const parseQuota = (): { value: number | null; error: string | null } => {
    const trimmed = quota.trim();
    if (!trimmed) return { value: null, error: null };
    const mb = Number(trimmed);
    if (!Number.isFinite(mb) || mb <= 0) {
      return { value: null, error: 'Quota must be a number of megabytes greater than zero, or empty for unlimited.' };
    }
    return { value: Math.round(mb * MB), error: null };
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const parsed = parseQuota();
    if (parsed.error) {
      setError(parsed.error);
      return;
    }
    if (!editing) {
      const usernameError = validateUsername(username);
      if (usernameError) {
        setError(usernameError);
        return;
      }
      const passwordError = accountPasswordError(password, username);
      if (passwordError) {
        setError(passwordError);
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const created = await createUser({
          username: username.trim(),
          password,
          role,
          quotaBytes: parsed.value ?? undefined,
        });
        onSaved(created, true);
      } catch (caught) {
        setError(caught instanceof ApiError ? caught.message : 'Could not save the account. Try again.');
        setBusy(false);
      }
      return;
    }
    const body: UserUpdate = {};
    if (role !== user.role) body.role = role;
    if (parsed.value === null) {
      if (user.quotaBytes !== null) body.clearQuota = true;
    } else if (parsed.value !== user.quotaBytes) {
      body.quotaBytes = parsed.value;
    }
    if (disable2fa && user.twoFactorEnabled && !ownAccount) body.disable2fa = true;
    if (password) {
      const passwordError = accountPasswordError(password, user.username);
      if (passwordError) {
        setError(passwordError);
        return;
      }
      body.password = password;
    }
    if (Object.keys(body).length === 0) {
      onClose();
      return;
    }
    setError(null);
    if (body.password || body.disable2fa) {
      setPendingReset(body);
      return;
    }
    setBusy(true);
    try {
      const updated = await updateUser(user.id, body);
      onSaved(updated, false);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save the account. Try again.');
      setBusy(false);
    }
  };

  const saveReset = async (confirmToken: string) => {
    if (!user || !pendingReset || busy) return;
    const body = pendingReset;
    setPendingReset(null);
    setResetting(true);
    setBusy(true);
    setError(null);
    try {
      const updated = await updateUser(user.id, body, confirmToken);
      onSaved(updated, false);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save the account. Try again.');
      setBusy(false);
      setResetting(false);
    }
  };

  const resetSummary = pendingReset
    ? [pendingReset.password ? 'password' : null, pendingReset.disable2fa ? 'two-factor login' : null]
        .filter(Boolean)
        .join(' and ')
    : '';

  return (
    <>
    <Modal
      open={open && pendingReset === null && !resetting}
      onClose={() => {
        if (!busy) onClose();
      }}
      title={editing ? 'Edit account' : 'Add user'}
      description={
        editing
          ? `Account “${user.username}”. File counts and usage stay as they are.`
          : 'Create an account on this instance. Share the username and password with the person.'
      }
      footer={
        <>
          <button type="button" className="btn btn-ghost" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" form="user-form" className="btn btn-primary" disabled={busy}>
            {busy ? <Spinner size={16} /> : null}
            {busy ? 'Saving…' : editing ? 'Save account' : 'Create account'}
          </button>
        </>
      }
    >
      <form id="user-form" className="form" onSubmit={submit} noValidate>
        {!editing && (
          <div className="field">
            <label htmlFor="user-username">Username</label>
            <input
              id="user-username"
              className="input"
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              data-autofocus
              required
            />
            <p className="hint">3–32 letters, numbers, dots, dashes, or underscores.</p>
          </div>
        )}
        <div className="field">
          <label htmlFor="user-password">{editing ? 'Reset password' : 'Password'}</label>
          <div className="input-wrap">
            <input
              id="user-password"
              className="input mono"
              type="text"
              autoComplete="off"
              spellCheck={false}
              placeholder={editing ? 'Leave empty to keep the current password' : 'At least 10 characters'}
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              data-autofocus={!editing ? undefined : true}
            />
            <button
              type="button"
              className="input-action input-action-text"
              onClick={() => setPassword(generatePassword())}
            >
              Generate
            </button>
          </div>
          <p className="hint">
            {editing
              ? 'A new password signs this user out everywhere and replaces their API token.'
              : 'At least 10 characters. Stored as an Argon2 hash.'}
          </p>
        </div>
        {editing && user.twoFactorEnabled && !ownAccount && (
          <>
            <label className="check">
              <input
                type="checkbox"
                checked={disable2fa}
                onChange={(event) => setDisable2fa(event.target.checked)}
              />
              Reset two-factor authentication
            </label>
            <p className="hint">
              Turns off two-factor login, clears recovery codes, signs this user out everywhere, and replaces their
              API token.
            </p>
          </>
        )}
        {ownAccount && user.twoFactorEnabled && (
          <p className="hint">
            Turn off your own two-factor authentication in{' '}
            <Link to="/dashboard/settings" onClick={onClose}>
              Settings
            </Link>
            .
          </p>
        )}
        <div className="form-row">
          <div className="field">
            <label htmlFor="user-role">Role</label>
            <select
              id="user-role"
              className="input"
              value={role}
              onChange={(event) => setRole(event.target.value as Role)}
            >
              <option value="user">Member</option>
              <option value="admin">Admin</option>
            </select>
            <p className="hint">Admins can manage users and instance settings.</p>
          </div>
          <div className="field">
            <label htmlFor="user-quota">Storage quota (MB)</label>
            <input
              id="user-quota"
              className="input"
              inputMode="decimal"
              placeholder="Unlimited"
              value={quota}
              onChange={(event) => setQuota(event.target.value)}
            />
            <p className="hint">Leave empty for unlimited storage.</p>
          </div>
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
      </form>
    </Modal>
    <ConfirmIdentityDialog
      open={open && pendingReset !== null}
      onClose={() => setPendingReset(null)}
      title={`Reset ${resetSummary || 'login'}?`}
      description={
        user ? (
          <>
            Reset the {resetSummary || 'login'} for <strong>{user.username}</strong>. This signs them out everywhere
            and replaces their API token. Confirm your own identity to continue.
          </>
        ) : (
          ''
        )
      }
      confirmLabel="Confirm and reset"
      tone="danger"
      twoFactorEnabled={actor?.twoFactorEnabled ?? false}
      onToken={(confirmToken) => void saveReset(confirmToken)}
    />
    </>
  );
}

export function UsersPage() {
  useTitle('Users');
  const { user: currentUser, refreshUser } = useAuth();
  const { notify } = useToast();
  const [users, setUsers] = useState<User[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<User | null>(null);
  const [deleting, setDeleting] = useState<User | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const load = useCallback(() => setReload((value) => value + 1), []);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    listUsers(controller.signal)
      .then((list) => {
        setUsers(list);
        setLoading(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load the accounts.');
        setLoading(false);
      });
    return () => controller.abort();
  }, [reload]);

  const confirmDelete = async () => {
    if (!deleting) return;
    setDeleteBusy(true);
    setDeleteError(null);
    try {
      await deleteUser(deleting.id);
      notify(`Deleted account “${deleting.username}”.`, 'ok');
      setDeleting(null);
      setDeleteBusy(false);
      load();
    } catch (caught) {
      setDeleteError(caught instanceof ApiError ? caught.message : 'Could not delete the account. Try again.');
      setDeleteBusy(false);
    }
  };

  const count = users?.length ?? 0;

  return (
    <>
      <PageHead
        title="Users"
        sub={
          users
            ? `${count} account${count === 1 ? '' : 's'} · Roles, storage quotas, and password resets.`
            : 'Roles, storage quotas, and password resets.'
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
          <UserPlus size={16} aria-hidden="true" /> Add user
        </button>
      </PageHead>

      {error && <ErrorBanner message={error} onRetry={load} />}
      {!users && loading && <LoadingBlock label="Loading accounts…" />}

      {users && users.length > 0 && (
        <div className={`panel table-panel ${loading ? 'is-loading' : ''}`.trim()} aria-busy={loading}>
          <div className="table-scroll">
            <table className="data-table user-table">
              <thead>
                <tr>
                  <th scope="col">Account</th>
                  <th scope="col">Role</th>
                  <th scope="col">Login</th>
                  <th scope="col">Files</th>
                  <th scope="col">Storage</th>
                  <th scope="col">Created</th>
                  <th scope="col">
                    <span className="sr-only">Actions</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {users.map((account) => {
                  const isSelf = account.id === currentUser?.id;
                  const quota = account.quotaBytes;
                  const percent = quota ? Math.min(100, Math.round((account.usedBytes / quota) * 100)) : 0;
                  const over = quota !== null && account.usedBytes > quota;
                  return (
                    <tr key={account.id}>
                      <td>
                        <span className="user-cell">
                          <span className="avatar" aria-hidden="true">
                            {account.username.slice(0, 1).toUpperCase()}
                          </span>
                          <span className="user-cell-text">
                            <strong>{account.username}</strong>
                            {isSelf && <span className="badge badge-neutral">You</span>}
                          </span>
                        </span>
                      </td>
                      <td>
                        <span className={`badge ${account.role === 'admin' ? 'badge-ember' : 'badge-neutral'}`}>
                          {account.role === 'admin' ? 'Admin' : 'Member'}
                        </span>
                      </td>
                      <td>
                        <span className={`badge ${account.twoFactorEnabled ? 'badge-ok' : 'badge-neutral'}`}>
                          {account.twoFactorEnabled ? '2FA' : 'Password'}
                        </span>
                      </td>
                      <td>{account.fileCount}</td>
                      <td>
                        <div className="quota-cell">
                          <span>
                            {formatBytes(account.usedBytes)}
                            {quota !== null ? ` of ${formatBytes(quota)}` : ' · unlimited'}
                          </span>
                          {quota !== null && (
                            <span className={`quota-bar ${over ? 'is-over' : ''}`.trim()} aria-hidden="true">
                              <span style={{ width: `${percent}%` }} />
                            </span>
                          )}
                        </div>
                      </td>
                      <td className="nowrap">{formatDate(account.createdAt)}</td>
                      <td>
                        <span className="row-actions">
                          <button
                            type="button"
                            className="icon-btn"
                            onClick={() => {
                              setEditing(account);
                              setDialogOpen(true);
                            }}
                            title="Edit account"
                            aria-label={`Edit account ${account.username}`}
                          >
                            <Pencil size={16} aria-hidden="true" />
                          </button>
                          {!isSelf && (
                            <button
                              type="button"
                              className="icon-btn icon-btn-danger"
                              onClick={() => {
                                setDeleteError(null);
                                setDeleting(account);
                              }}
                              title="Delete account"
                              aria-label={`Delete account ${account.username}`}
                            >
                              <Trash2 size={16} aria-hidden="true" />
                            </button>
                          )}
                        </span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      <UserDialog
        open={dialogOpen}
        user={editing}
        isSelf={editing?.id === currentUser?.id}
        onClose={() => {
          setDialogOpen(false);
          setEditing(null);
        }}
        onSaved={(saved, created) => {
          setDialogOpen(false);
          setEditing(null);
          notify(created ? `Account “${saved.username}” created.` : `Account “${saved.username}” updated.`, 'ok');
          load();
          if (saved.id === currentUser?.id) void refreshUser();
        }}
      />

      <ConfirmDialog
        open={deleting !== null}
        title="Delete this account?"
        message={
          deleting ? (
            <>
              <strong>{deleting.username}</strong> and their {deleting.fileCount} file
              {deleting.fileCount === 1 ? '' : 's'} ({formatBytes(deleting.usedBytes)}) will be removed from disk,
              along with their links and folders. This cannot be undone.
            </>
          ) : null
        }
        confirmLabel="Delete account"
        busyLabel="Deleting…"
        busy={deleteBusy}
        error={deleteError}
        onConfirm={confirmDelete}
        onClose={() => {
          setDeleting(null);
          setDeleteError(null);
        }}
      />

      <InvitePanel />
    </>
  );
}

function InvitePanel() {
  const { notify } = useToast();
  const [invites, setInvites] = useState<InviteItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [maxUses, setMaxUses] = useState('1');
  const [expiresHours, setExpiresHours] = useState('');
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setError(null);
    listInvites(controller.signal)
      .then((list) => setInvites(list))
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load invite codes.');
      });
    return () => controller.abort();
  }, [reload]);

  const create = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const body: { maxUses?: number; expiresIn?: string } = {};
    if (maxUses.trim()) {
      const uses = Number(maxUses.trim());
      if (!Number.isInteger(uses) || uses < 1 || uses > 10000) {
        setFormError('Uses must be a whole number from 1 to 10000, or empty for no limit.');
        return;
      }
      body.maxUses = uses;
    }
    if (expiresHours.trim()) {
      const hours = Number(expiresHours.trim());
      const seconds = Math.round(hours * 3600);
      if (!Number.isFinite(hours) || hours <= 0 || seconds < 1) {
        setFormError('Expiry must be a number of hours greater than zero, or empty for no expiry.');
        return;
      }
      // The server reads whole seconds, so decimal hours work too.
      body.expiresIn = `${seconds}s`;
    }
    setBusy(true);
    setFormError(null);
    try {
      await createInvite(body);
      notify('Invite code created. Share it with the person you want to invite.', 'ok');
      setMaxUses('1');
      setExpiresHours('');
      setReload((value) => value + 1);
    } catch (caught) {
      setFormError(caught instanceof ApiError ? caught.message : 'Could not create the invite code. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const revoke = async (id: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await deleteInvite(id);
      notify('Invite code revoked.', 'ok');
      setReload((value) => value + 1);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not revoke the invite code. Try again.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="panel settings-panel invite-panel" aria-labelledby="invites-title">
      <header className="panel-head">
        <div>
          <h2 id="invites-title">
            <Ticket size={17} aria-hidden="true" /> Invite codes
          </h2>
          <p className="panel-sub">
            Invite codes let people create an account even while open sign-up is off. Each code can have a use limit
            and an expiry time.
          </p>
        </div>
      </header>
      <form className="form invite-form" onSubmit={create} noValidate>
        <div className="field">
          <label htmlFor="invite-max-uses">Max uses</label>
          <input
            id="invite-max-uses"
            className="input"
            inputMode="numeric"
            placeholder="No limit"
            value={maxUses}
            onChange={(event) => setMaxUses(event.target.value)}
          />
        </div>
        <div className="field">
          <label htmlFor="invite-expires">Expires after (hours)</label>
          <input
            id="invite-expires"
            className="input"
            inputMode="decimal"
            placeholder="Never"
            value={expiresHours}
            onChange={(event) => setExpiresHours(event.target.value)}
          />
        </div>
        <button type="submit" className="btn btn-primary" disabled={busy}>
          {busy ? <Spinner size={16} /> : <Ticket size={16} aria-hidden="true" />}
          {busy ? 'Creating…' : 'Create invite code'}
        </button>
      </form>
      {formError && (
        <p className="form-error" role="alert">
          {formError}
        </p>
      )}
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {!invites && !error && <LoadingBlock label="Loading invite codes…" />}
      {invites && invites.length === 0 && (
        <p className="panel-empty">No invite codes yet. Create one above to invite someone.</p>
      )}
      {invites && invites.length > 0 && (
        <ol className="event-list invite-list">
          {invites.map((invite) => (
            <li key={invite.id} className="event-row invite-row">
              <span className={`badge ${invite.active ? 'badge-ok' : 'badge-neutral'}`}>
                {invite.active ? 'Active' : 'Inactive'}
              </span>
              <code className="mono invite-code">{invite.code}</code>
              <span className="event-text">
                <span>
                  {invite.uses} of {invite.maxUses ?? '∞'} uses
                  {invite.expiresAt ? ` · expires ${formatDateTime(invite.expiresAt)}` : ' · no expiry'}
                </span>
              </span>
              <span className="row-actions">
                <CopyButton
                  text={invite.code}
                  label="Copy"
                  copiedLabel="Copied"
                  className="btn btn-ghost btn-sm"
                />
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => void revoke(invite.id)}
                  disabled={busy}
                >
                  Revoke
                </button>
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
