import { useEffect, useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import {
  Download,
  Eye,
  EyeOff,
  FileText,
  KeyRound,
  Laptop,
  LogOut,
  Mail,
  RefreshCw,
  Save,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { PageHead } from './PageHead';
import { BackupPanel } from './BackupPanel';
import { ConfirmIdentityDialog } from '../../components/ConfirmIdentityDialog';
import { CopyButton } from '../../components/CopyButton';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import { ThemeSwitch } from '../../components/ThemeSwitch';
import {
  ApiError,
  deleteAccount,
  disableTwoFactor,
  enableTwoFactor,
  exportAccount,
  getServerSettings,
  listSessions,
  resendVerification,
  revokeOtherSessions,
  revokeSession,
  setupTwoFactor,
  updateEmail,
  updateMe,
  updateServerSettings,
  type ServerSettings,
  type SessionItem,
  type TwoFactorSetup,
} from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { formatBytes, formatDate, formatDateTime, formatNumber } from '../../lib/format';
import { validateEmail, validatePassword, validateUsername } from '../../lib/validate';

const MB = 1024 * 1024;

function ProfilePanel() {
  const { user, applyUser } = useAuth();
  const { notify } = useToast();
  const [username, setUsername] = useState(user?.username ?? '');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setUsername(user?.username ?? '');
  }, [user?.username]);

  if (!user) return null;
  const trimmed = username.trim();
  const unchanged = trimmed === user.username;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const validation = validateUsername(username);
    if (validation) {
      setError(validation);
      return;
    }
    if (unchanged) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await updateMe({ username: trimmed });
      applyUser(updated);
      notify('Profile updated.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save your profile. Try again.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="profile-title">
      <header className="panel-head">
        <div>
          <h2 id="profile-title">Profile</h2>
          <p className="panel-sub">Your username appears in the dashboard and on your API token.</p>
        </div>
      </header>
      <form className="form settings-form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="settings-username">Username</label>
          <input
            id="settings-username"
            className="input"
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            value={username}
            onChange={(event) => setUsername(event.target.value)}
            aria-invalid={error ? true : undefined}
          />
          <p className="hint">3–32 letters, numbers, dots, dashes, or underscores. Signed in as {user.role === 'admin' ? 'an admin' : 'a member'}.</p>
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="settings-actions">
          <button type="submit" className="btn btn-primary" disabled={busy || unchanged}>
            {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
            {busy ? 'Saving…' : 'Save username'}
          </button>
          {unchanged && <span className="hint">No changes yet.</span>}
        </div>
      </form>
    </section>
  );
}

function PasswordPanel({ onSecurityChange }: { onSecurityChange: () => void }) {
  const { notify } = useToast();
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [confirm, setConfirm] = useState('');
  const [show, setShow] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!current) {
      setError('Enter your current password.');
      return;
    }
    const validation = validatePassword(next);
    if (validation) {
      setError(validation);
      return;
    }
    if (next !== confirm) {
      setError('The new passwords do not match.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await updateMe({ currentPassword: current, newPassword: next });
      setCurrent('');
      setNext('');
      setConfirm('');
      onSecurityChange();
      notify('Password changed. Other browsers were signed out.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not change your password. Try again.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="password-title">
      <header className="panel-head">
        <div>
          <h2 id="password-title">Password</h2>
          <p className="panel-sub">Use at least 10 characters. Changing your password signs out every other browser and replaces your API token. This browser stays in.</p>
        </div>
      </header>
      <form className="form settings-form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="settings-current">Current password</label>
          <input
            id="settings-current"
            className="input"
            type={show ? 'text' : 'password'}
            autoComplete="current-password"
            value={current}
            onChange={(event) => setCurrent(event.target.value)}
          />
        </div>
        <div className="form-row">
          <div className="field">
            <label htmlFor="settings-new">New password</label>
            <input
              id="settings-new"
              className="input"
              type={show ? 'text' : 'password'}
              autoComplete="new-password"
              value={next}
              onChange={(event) => setNext(event.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="settings-confirm">Repeat new password</label>
            <input
              id="settings-confirm"
              className="input"
              type={show ? 'text' : 'password'}
              autoComplete="new-password"
              value={confirm}
              onChange={(event) => setConfirm(event.target.value)}
            />
          </div>
        </div>
        <label className="check">
          <input type="checkbox" checked={show} onChange={(event) => setShow(event.target.checked)} />
          {show ? <EyeOff size={14} aria-hidden="true" /> : <Eye size={14} aria-hidden="true" />}
          Show passwords
        </label>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="settings-actions">
          <button type="submit" className="btn btn-primary" disabled={busy}>
            {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
            {busy ? 'Changing…' : 'Change password'}
          </button>
        </div>
      </form>
    </section>
  );
}

function TwoFactorPanel({ onSecurityChange }: { onSecurityChange: () => void }) {
  const { user, refreshUser } = useAuth();
  const { notify } = useToast();
  const [password, setPassword] = useState('');
  const [setup, setSetup] = useState<TwoFactorSetup | null>(null);
  const [code, setCode] = useState('');
  const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
  const [savedCodes, setSavedCodes] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const enabled = user?.twoFactorEnabled ?? false;

  const reset = () => {
    setPassword('');
    setSetup(null);
    setCode('');
    setRecoveryCodes(null);
    setSavedCodes(false);
    setError(null);
    setBusy(false);
  };

  const startSetup = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!password) {
      setError('Enter your current password.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await setupTwoFactor(password);
      setSetup(result);
      setPassword('');
      setCode('');
      setBusy(false);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not start two-factor setup. Try again.');
      setBusy(false);
    }
  };

  const finishSetup = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!code.trim()) {
      setError('Enter the 6-digit code from your authenticator app.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await enableTwoFactor(code.trim());
      setRecoveryCodes(result.recoveryCodes);
      setSetup(null);
      setCode('');
      await refreshUser();
      onSecurityChange();
      notify('Two-factor authentication is on.', 'ok');
      setBusy(false);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not turn on two-factor authentication. Try again.');
      setBusy(false);
    }
  };

  const turnOff = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!password) {
      setError('Enter your current password.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await disableTwoFactor(password);
      setPassword('');
      await refreshUser();
      onSecurityChange();
      notify('Two-factor authentication is off.', 'ok');
      setBusy(false);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not turn off two-factor authentication. Try again.');
      setBusy(false);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="two-factor-title">
      <header className="panel-head">
        <div>
          <h2 id="two-factor-title">
            <ShieldCheck size={17} aria-hidden="true" /> Two-factor authentication
          </h2>
          <p className="panel-sub">Ask for a code from an authenticator app when you sign in.</p>
        </div>
        <span className={`badge ${enabled ? 'badge-ok' : 'badge-neutral'}`}>{enabled ? 'On' : 'Off'}</span>
      </header>

      {recoveryCodes ? (
        <div className="security-box">
          <p>
            <strong>Save your recovery codes.</strong> Each code signs you in once if you lose your authenticator. They
            are shown only now.
          </p>
          <ul className="recovery-codes" aria-label="Recovery codes">
            {recoveryCodes.map((recoveryCode) => (
              <li key={recoveryCode} className="mono">
                {recoveryCode}
              </li>
            ))}
          </ul>
          <div className="settings-actions">
            <CopyButton text={recoveryCodes.join('\n')} label="Copy all codes" />
          </div>
          <label className="check">
            <input type="checkbox" checked={savedCodes} onChange={(event) => setSavedCodes(event.target.checked)} />
            I saved these codes somewhere safe
          </label>
          <div className="settings-actions">
            <button type="button" className="btn btn-primary" disabled={!savedCodes} onClick={reset}>
              Done
            </button>
          </div>
        </div>
      ) : enabled ? (
        <form className="form settings-form" onSubmit={turnOff} noValidate>
          <p className="hint">
            Sign-in asks for a code from your authenticator app. Turning this off signs out every other browser and
            replaces your API token.
          </p>
          <div className="field">
            <label htmlFor="twofactor-off-password">Current password</label>
            <input
              id="twofactor-off-password"
              className="input"
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </div>
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
          <div className="settings-actions">
            <button type="submit" className="btn btn-ghost" disabled={busy}>
              {busy ? <Spinner size={16} /> : <KeyRound size={16} aria-hidden="true" />}
              {busy ? 'Turning off…' : 'Turn off two-factor authentication'}
            </button>
          </div>
        </form>
      ) : setup ? (
        <form className="form settings-form" onSubmit={finishSetup} noValidate>
          <div className="security-box">
            <p className="hint">Add this key to your authenticator app, then enter the 6-digit code it shows.</p>
            <div className="secret-row">
              <code className="mono secret-value">{setup.secret}</code>
              <CopyButton text={setup.secret} label="Copy key" />
            </div>
            <p className="hint">
              On a phone with an authenticator app, you can also <a href={setup.otpauthUrl}>open the setup link</a>.
            </p>
          </div>
          <div className="field">
            <label htmlFor="twofactor-code">6-digit code</label>
            <input
              id="twofactor-code"
              className="input mono"
              inputMode="numeric"
              autoComplete="one-time-code"
              placeholder="123456"
              value={code}
              onChange={(event) => setCode(event.target.value)}
              data-autofocus
              autoFocus
            />
          </div>
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
          <div className="settings-actions">
            <button type="submit" className="btn btn-primary" disabled={busy}>
              {busy ? <Spinner size={16} /> : <ShieldCheck size={16} aria-hidden="true" />}
              {busy ? 'Checking…' : 'Turn on two-factor authentication'}
            </button>
            <button type="button" className="btn btn-ghost" onClick={reset} disabled={busy}>
              Cancel
            </button>
          </div>
        </form>
      ) : (
        <form className="form settings-form" onSubmit={startSetup} noValidate>
          <div className="field">
            <label htmlFor="twofactor-start-password">Current password</label>
            <input
              id="twofactor-start-password"
              className="input"
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
            <p className="hint">Confirm your password to get an authenticator setup key.</p>
          </div>
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
          <div className="settings-actions">
            <button type="submit" className="btn btn-primary" disabled={busy}>
              {busy ? <Spinner size={16} /> : <ShieldCheck size={16} aria-hidden="true" />}
              {busy ? 'Preparing…' : 'Set up two-factor authentication'}
            </button>
          </div>
        </form>
      )}
    </section>
  );
}

function deviceLabel(userAgent: string | null): string {
  if (!userAgent) return 'Unknown device';
  const browser = /Edg\//.test(userAgent)
    ? 'Edge'
    : /Firefox\//.test(userAgent)
      ? 'Firefox'
      : /Chrome\//.test(userAgent)
        ? 'Chrome'
        : /Safari\//.test(userAgent)
          ? 'Safari'
          : /curl|python|wget|httpie|go-http/i.test(userAgent)
            ? 'App or script'
            : 'Browser';
  const system = /Windows/.test(userAgent)
    ? 'Windows'
    : /Android/.test(userAgent)
      ? 'Android'
      : /iPhone|iPad/.test(userAgent)
        ? 'iOS'
        : /Mac OS X|Macintosh/.test(userAgent)
          ? 'macOS'
          : /Linux/.test(userAgent)
            ? 'Linux'
            : '';
  return system ? `${browser} on ${system}` : browser;
}

function SessionsPanel({ refreshKey }: { refreshKey: number }) {
  const { notify } = useToast();
  const [sessions, setSessions] = useState<SessionItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setError(null);
    listSessions(controller.signal)
      .then((list) => setSessions(list))
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your sessions.');
      });
    return () => controller.abort();
  }, [reload, refreshKey]);

  const revoke = async (id: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await revokeSession(id);
      notify('Signed out that browser.', 'ok');
      setReload((value) => value + 1);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not sign out that session. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const revokeOthers = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const result = await revokeOtherSessions();
      notify(
        result.revoked > 0
          ? `Signed out ${result.revoked} other session${result.revoked === 1 ? '' : 's'}.`
          : 'No other sessions were open.',
        'ok',
      );
      setReload((value) => value + 1);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not sign out the other sessions. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const others = sessions?.filter((session) => !session.current).length ?? 0;

  return (
    <section className="panel settings-panel" aria-labelledby="sessions-title">
      <header className="panel-head">
        <div>
          <h2 id="sessions-title">
            <Laptop size={17} aria-hidden="true" /> Active sessions
          </h2>
          <p className="panel-sub">Browsers and apps that are signed in to your account right now.</p>
        </div>
        <button
          type="button"
          className="btn btn-ghost btn-sm"
          onClick={() => setReload((value) => value + 1)}
          disabled={busy}
        >
          <RefreshCw size={14} aria-hidden="true" /> Refresh
        </button>
      </header>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {!sessions && !error && <LoadingBlock label="Loading sessions…" />}
      {sessions && sessions.length === 0 && <p className="panel-empty">No active sessions.</p>}
      {sessions && sessions.length > 0 && (
        <ul className="event-list session-list">
          {sessions.map((session) => (
            <li key={session.id} className="event-row session-row">
              <span className="event-text">
                <strong>{deviceLabel(session.userAgent)}</strong>
                {session.current && <span className="badge badge-ok">This browser</span>}
                <span>
                  {[
                    session.ip,
                    `Signed in ${formatDateTime(session.createdAt)}`,
                    `Expires ${formatDate(session.expiresAt)}`,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </span>
              </span>
              {!session.current && (
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => void revoke(session.id)}
                  disabled={busy}
                >
                  Sign out
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {others > 0 && (
        <div className="settings-actions session-actions">
          <button type="button" className="btn btn-ghost" onClick={() => void revokeOthers()} disabled={busy}>
            {busy ? <Spinner size={16} /> : <LogOut size={16} aria-hidden="true" />}
            Sign out {others} other session{others === 1 ? '' : 's'}
          </button>
        </div>
      )}
    </section>
  );
}

function InstancePanel() {
  const { refreshSetup, user } = useAuth();
  const { notify } = useToast();
  const [settings, setSettings] = useState<ServerSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [name, setName] = useState('');
  const [registration, setRegistration] = useState(false);
  const [defaultQuota, setDefaultQuota] = useState('');
  const [requireTwoFactor, setRequireTwoFactor] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    setSettings(null);
    setError(null);
    getServerSettings()
      .then((result) => {
        if (!alive) return;
        setSettings(result);
        setName(result.instanceName);
        setRegistration(result.registrationEnabled);
        setDefaultQuota(
          result.defaultQuotaBytes ? String(Math.round((result.defaultQuotaBytes / MB) * 100) / 100) : '',
        );
        setRequireTwoFactor(result.requireAdmin2fa);
      })
      .catch((caught) => {
        if (!alive) return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load instance settings.');
      });
    return () => {
      alive = false;
    };
  }, [reload]);

  const parsedQuota = (): number | null | undefined => {
    const trimmed = defaultQuota.trim();
    if (!trimmed) return null;
    const mb = Number(trimmed);
    if (!Number.isFinite(mb) || mb <= 0) return undefined;
    return Math.round(mb * MB);
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || !settings) return;
    const trimmed = name.trim();
    if (!trimmed || trimmed.length > 60) {
      setFormError('Instance name must be between 1 and 60 characters.');
      return;
    }
    const quotaBytes = parsedQuota();
    if (quotaBytes === undefined) {
      setFormError('Default quota must be a number of megabytes greater than zero, or empty for unlimited.');
      return;
    }
    setBusy(true);
    setFormError(null);
    try {
      const payload: Parameters<typeof updateServerSettings>[0] = {
        instanceName: trimmed,
        registrationEnabled: registration,
        requireAdmin2fa: requireTwoFactor,
      };
      if (quotaBytes === null) {
        if (settings.defaultQuotaBytes !== null) payload.clearDefaultQuota = true;
      } else if (quotaBytes !== settings.defaultQuotaBytes) {
        payload.defaultQuotaBytes = quotaBytes;
      }
      const result = await updateServerSettings(payload);
      setSettings(result);
      setName(result.instanceName);
      setDefaultQuota(
        result.defaultQuotaBytes ? String(Math.round((result.defaultQuotaBytes / MB) * 100) / 100) : '',
      );
      setRequireTwoFactor(result.requireAdmin2fa);
      await refreshSetup();
      notify('Instance settings saved.', 'ok');
    } catch (caught) {
      setFormError(caught instanceof ApiError ? caught.message : 'Could not save the instance settings. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const unchanged =
    settings !== null &&
    name.trim() === settings.instanceName &&
    registration === settings.registrationEnabled &&
    requireTwoFactor === settings.requireAdmin2fa &&
    parsedQuota() === settings.defaultQuotaBytes;

  return (
    <section className="panel settings-panel" aria-labelledby="instance-title">
      <header className="panel-head">
        <div>
          <h2 id="instance-title">Instance</h2>
          <p className="panel-sub">Admin settings for this Swoopd server.</p>
        </div>
      </header>
      {error && <ErrorBanner message={error} onRetry={() => setReload((value) => value + 1)} />}
      {!settings && !error && <LoadingBlock label="Loading instance settings…" />}
      {settings && (
        <>
          <form className="form settings-form" onSubmit={submit} noValidate>
            <div className="field">
              <label htmlFor="settings-instance">Instance name</label>
              <input
                id="settings-instance"
                className="input"
                maxLength={60}
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
              <p className="hint">Shown in the sidebar, page title, and the public stats endpoint.</p>
            </div>
            <label className="check">
              <input
                type="checkbox"
                checked={registration}
                onChange={(event) => setRegistration(event.target.checked)}
              />
              Allow new accounts to register from the sign-in page
            </label>
            <div className="field">
              <label htmlFor="settings-default-quota">Default quota for new accounts (MB)</label>
              <input
                id="settings-default-quota"
                className="input"
                inputMode="decimal"
                placeholder="Unlimited"
                value={defaultQuota}
                onChange={(event) => setDefaultQuota(event.target.value)}
              />
              <p className="hint">Applied to accounts that register themselves. Leave empty for unlimited storage.</p>
            </div>
            <label className="check">
              <input
                type="checkbox"
                checked={requireTwoFactor}
                disabled={!user?.twoFactorEnabled}
                onChange={(event) => setRequireTwoFactor(event.target.checked)}
              />
              Require two-factor authentication for admin pages
            </label>
            <p className="hint">
              {user?.twoFactorEnabled
                ? 'Admins without two-factor authentication are blocked from admin pages until they turn it on in Settings.'
                : 'Turn on two-factor authentication for your own account first.'}
            </p>
            {formError && (
              <p className="form-error" role="alert">
                {formError}
              </p>
            )}
            <div className="settings-actions">
              <button type="submit" className="btn btn-primary" disabled={busy || unchanged}>
                {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
                {busy ? 'Saving…' : 'Save instance settings'}
              </button>
            </div>
          </form>
          <dl className="facts">
            <div>
              <dt>Version</dt>
              <dd className="mono">v{settings.version}</dd>
            </div>
            <div>
              <dt>Max upload</dt>
              <dd>{settings.maxUploadMb} MB per file</dd>
            </div>
            <div>
              <dt>Files</dt>
              <dd>{formatNumber(settings.fileCount)}</dd>
            </div>
            <div>
              <dt>Accounts</dt>
              <dd>{formatNumber(settings.userCount)}</dd>
            </div>
            <div>
              <dt>Storage in use</dt>
              <dd>{formatBytes(settings.storageBytes)}</dd>
            </div>
          </dl>
          <p className="hint">
            The upload size limit and cleanup interval come from environment variables. Restart the container
            to change them.
          </p>
        </>
      )}
    </section>
  );
}

function EmailPanel() {
  const { user, setup, applyUser } = useAuth();
  const { notify } = useToast();
  const emailEnabled = setup?.emailEnabled ?? false;
  const [email, setEmail] = useState(user?.email ?? '');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [resending, setResending] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);

  useEffect(() => {
    setEmail(user?.email ?? '');
  }, [user?.email]);

  if (!user) return null;
  const trimmed = email.trim();
  const unchanged = trimmed.toLowerCase() === (user.email ?? '').toLowerCase();

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (busy || unchanged) return;
    const problem = validateEmail(trimmed);
    if (problem) {
      setError(problem);
      return;
    }
    setError(null);
    setConfirmOpen(true);
  };

  const saveEmail = async (confirmToken: string, value: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await updateEmail(value, confirmToken);
      applyUser(updated);
      setEmail(updated.email ?? '');
      if (!updated.email) {
        notify('Email address removed.', 'ok');
      } else if (updated.emailVerified) {
        notify('Email saved.', 'ok');
      } else if (emailEnabled) {
        notify('Email saved. Check your inbox for the verification link.', 'ok');
      } else {
        notify('Email saved. Email delivery is off on this server.', 'ok');
      }
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save your email. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const resend = async () => {
    if (resending) return;
    setResending(true);
    setError(null);
    try {
      await resendVerification();
      notify('Verification email sent.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not send the email. Try again.');
    } finally {
      setResending(false);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="email-title">
      <header className="panel-head">
        <div>
          <h2 id="email-title">
            <Mail size={17} aria-hidden="true" /> Email
          </h2>
          <p className="panel-sub">
            Used for password resets and account verification. It is never shown on your public bio page.
          </p>
        </div>
      </header>
      <div className="email-status">
        <span className="hint">Current</span>
        {user.email ? <strong className="mono">{user.email}</strong> : <span className="hint">No email added</span>}
        {user.email &&
          (user.emailVerified ? (
            <span className="badge badge-ok">Verified</span>
          ) : (
            <span className="badge badge-warn">Not verified</span>
          ))}
      </div>
      {!emailEnabled && (
        <p className="hint">
          Email delivery is not turned on for this server. Ask the admin to set SMTP_URL before relying on password
          reset emails.
        </p>
      )}
      <form className="form settings-form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="settings-email">Email address</label>
          <input
            id="settings-email"
            className="input"
            type="email"
            autoComplete="email"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="you@example.com"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
          />
          <p className="hint">
            Leave it empty and save to remove your email. You can still sign in with your username. Saving asks for
            your password again.
          </p>
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <div className="settings-actions">
          <button type="submit" className="btn btn-primary" disabled={busy || unchanged}>
            {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
            {busy ? 'Saving…' : trimmed ? 'Save email' : 'Remove email'}
          </button>
          {user.email && !user.emailVerified && emailEnabled && (
            <button type="button" className="btn btn-ghost" onClick={() => void resend()} disabled={resending}>
              {resending ? <Spinner size={16} /> : <Mail size={16} aria-hidden="true" />}
              {resending ? 'Sending…' : 'Resend verification email'}
            </button>
          )}
        </div>
      </form>
      <ConfirmIdentityDialog
        open={confirmOpen}
        title={trimmed ? 'Change your email?' : 'Remove your email?'}
        description={
          trimmed
            ? `Confirm your identity to set your account email to ${trimmed}. A verification link will be sent to that address.`
            : 'Confirm your identity to remove the email address from your account.'
        }
        confirmLabel={trimmed ? 'Confirm and save' : 'Confirm and remove'}
        twoFactorEnabled={user.twoFactorEnabled}
        onToken={(token) => {
          setConfirmOpen(false);
          void saveEmail(token, trimmed);
        }}
        onClose={() => setConfirmOpen(false)}
      />
    </section>
  );
}

function AccountPanel() {
  const { user, signOut } = useAuth();
  const { notify } = useToast();
  const navigate = useNavigate();
  const [dialog, setDialog] = useState<'export' | 'delete' | null>(null);
  const [busy, setBusy] = useState<'export' | 'delete' | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (!user) return null;

  const runExport = async (token: string) => {
    setBusy('export');
    setError(null);
    try {
      const { blob, filename } = await exportAccount(token);
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = filename;
      document.body.appendChild(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 4000);
      notify('Account export downloaded.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not export your account data. Try again.');
    } finally {
      setBusy(null);
    }
  };

  const runDelete = async (token: string) => {
    setBusy('delete');
    setError(null);
    try {
      await deleteAccount(token);
      await signOut();
      navigate('/', { replace: true });
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not delete your account. Try again.');
      setBusy(null);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="account-title">
      <header className="panel-head">
        <div>
          <h2 id="account-title">Data and account</h2>
          <p className="panel-sub">
            Download a copy of your data or close your account. Both actions ask for your password again.
          </p>
        </div>
      </header>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      <div className="account-actions">
        <div className="account-action">
          <div>
            <h3>Download your data</h3>
            <p className="hint">
              Get a .tar archive with your profile, file list, links, bio page, domains, and uploaded files.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => setDialog('export')}
            disabled={busy !== null}
          >
            {busy === 'export' ? <Spinner size={16} /> : <Download size={16} aria-hidden="true" />}
            {busy === 'export' ? 'Preparing…' : 'Download data'}
          </button>
        </div>
        <div className="account-action account-action-danger">
          <div>
            <h3>Delete account</h3>
            <p className="hint">
              Removes your files, folders, links, bio page, custom domains, and email. This cannot be undone.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-danger"
            onClick={() => setDialog('delete')}
            disabled={busy !== null}
          >
            {busy === 'delete' ? <Spinner size={16} /> : <Trash2 size={16} aria-hidden="true" />}
            {busy === 'delete' ? 'Deleting…' : 'Delete account'}
          </button>
        </div>
      </div>
      <ConfirmIdentityDialog
        open={dialog === 'export'}
        title="Download your data"
        description="Confirm your identity to download an archive of your account and uploaded files."
        confirmLabel="Confirm and download"
        twoFactorEnabled={user.twoFactorEnabled}
        onToken={(token) => {
          setDialog(null);
          void runExport(token);
        }}
        onClose={() => setDialog(null)}
      />
      <ConfirmIdentityDialog
        open={dialog === 'delete'}
        title="Delete your account?"
        description="This permanently removes your files, folders, links, bio page, custom domains, sessions, and email address. This cannot be undone. If you are the last admin, add another admin first."
        confirmLabel="Confirm deletion"
        tone="danger"
        twoFactorEnabled={user.twoFactorEnabled}
        onToken={(token) => {
          setDialog(null);
          void runDelete(token);
        }}
        onClose={() => setDialog(null)}
      />
    </section>
  );
}

function LegalPanel() {
  const { notify } = useToast();
  const [settings, setSettings] = useState<ServerSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [operatorName, setOperatorName] = useState('');
  const [contactEmail, setContactEmail] = useState('');
  const [termsText, setTermsText] = useState('');
  const [privacyText, setPrivacyText] = useState('');
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(0);

  useEffect(() => {
    let alive = true;
    setSettings(null);
    setError(null);
    getServerSettings()
      .then((result) => {
        if (!alive) return;
        setSettings(result);
        setOperatorName(result.operatorName);
        setContactEmail(result.contactEmail ?? '');
        setTermsText(result.termsText);
        setPrivacyText(result.privacyText);
      })
      .catch((caught) => {
        if (!alive) return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load the legal pages settings.');
      });
    return () => {
      alive = false;
    };
  }, [reload]);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || !settings) return;
    const emailProblem = validateEmail(contactEmail);
    if (emailProblem) {
      setFormError(emailProblem);
      return;
    }
    if (operatorName.trim().length > 80) {
      setFormError('Operator name must be 80 characters or fewer.');
      return;
    }
    if (termsText.length > 20000 || privacyText.length > 20000) {
      setFormError('Each legal text must be 20,000 characters or fewer.');
      return;
    }
    setBusy(true);
    setFormError(null);
    try {
      const result = await updateServerSettings({
        operatorName: operatorName.trim(),
        contactEmail: contactEmail.trim(),
        termsText,
        privacyText,
      });
      setSettings(result);
      setOperatorName(result.operatorName);
      setContactEmail(result.contactEmail ?? '');
      setTermsText(result.termsText);
      setPrivacyText(result.privacyText);
      notify('Legal pages saved.', 'ok');
    } catch (caught) {
      setFormError(caught instanceof ApiError ? caught.message : 'Could not save the legal pages. Try again.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="panel settings-panel" aria-labelledby="legal-title">
      <header className="panel-head">
        <div>
          <h2 id="legal-title">
            <FileText size={17} aria-hidden="true" /> Legal pages
          </h2>
          <p className="panel-sub">
            Shown at /terms, /privacy, and /contact. Leave a text box empty to use the built-in template that describes
            how Swoopd works.
          </p>
        </div>
      </header>
      {error ? (
        <ErrorBanner message={error} onRetry={() => setReload((value) => value + 1)} />
      ) : !settings ? (
        <LoadingBlock label="Loading legal pages…" />
      ) : (
        <form className="form settings-form" onSubmit={submit} noValidate>
          {!settings.contactEmail && (
            <p className="hint legal-warning">
              No contact email is set. Visitors and abuse reports have no way to reach you. Add one below.
            </p>
          )}
          <div className="form-row">
            <div className="field">
              <label htmlFor="legal-operator">Operator name</label>
              <input
                id="legal-operator"
                className="input"
                maxLength={80}
                placeholder={settings.instanceName}
                value={operatorName}
                onChange={(event) => setOperatorName(event.target.value)}
              />
              <p className="hint">The person or business that runs this server. Defaults to the instance name.</p>
            </div>
            <div className="field">
              <label htmlFor="legal-contact">Contact email</label>
              <input
                id="legal-contact"
                className="input"
                type="email"
                autoComplete="email"
                placeholder="help@example.com"
                value={contactEmail}
                onChange={(event) => setContactEmail(event.target.value)}
              />
              <p className="hint">Shown on the Terms, Privacy, and contact pages for support and privacy requests.</p>
            </div>
          </div>
          <div className="field">
            <label htmlFor="legal-terms">Terms of Service</label>
            <textarea
              id="legal-terms"
              className="input textarea"
              rows={9}
              maxLength={20000}
              placeholder="Leave empty to use the built-in template."
              value={termsText}
              onChange={(event) => setTermsText(event.target.value)}
            />
          </div>
          <div className="field">
            <label htmlFor="legal-privacy">Privacy Policy</label>
            <textarea
              id="legal-privacy"
              className="input textarea"
              rows={9}
              maxLength={20000}
              placeholder="Leave empty to use the built-in template."
              value={privacyText}
              onChange={(event) => setPrivacyText(event.target.value)}
            />
            <p className="hint">
              Use a blank line between paragraphs. A line that starts with a number and a period, like “1. Your account”,
              becomes a heading. Lines that start with “- ” become a bullet list. The contact email is added to the
              built-in templates automatically.
            </p>
          </div>
          {formError && (
            <p className="form-error" role="alert">
              {formError}
            </p>
          )}
          <div className="settings-actions">
            <button type="submit" className="btn btn-primary" disabled={busy}>
              {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
              {busy ? 'Saving…' : 'Save legal pages'}
            </button>
            <span className="hint">
              Public pages:{' '}
              <Link to="/terms" target="_blank" rel="noreferrer">
                Terms
              </Link>{' '}
              ·{' '}
              <Link to="/privacy" target="_blank" rel="noreferrer">
                Privacy
              </Link>{' '}
              ·{' '}
              <Link to="/contact" target="_blank" rel="noreferrer">
                Contact
              </Link>
            </span>
          </div>
          <p className="hint">
            {settings.emailEnabled ? 'Email delivery is on.' : 'Email delivery is off (SMTP_URL is not set).'}{' '}
            {settings.legalUpdatedAt
              ? `Last saved ${formatDateTime(settings.legalUpdatedAt)}.`
              : 'Built-in templates are in use.'}
          </p>
        </form>
      )}
    </section>
  );
}

export function SettingsPage() {
  useTitle('Settings');
  const { user } = useAuth();
  const [sessionsKey, setSessionsKey] = useState(0);
  const refreshSessions = () => setSessionsKey((value) => value + 1);
  return (
    <>
      <PageHead title="Settings" sub="Your profile, email, password, two-factor login, active sessions, account data, theme, backups, and the instance itself." />
      <div className="settings-grid">
        <div className="settings-col">
          <ProfilePanel />
          <EmailPanel />
          <PasswordPanel onSecurityChange={refreshSessions} />
          <TwoFactorPanel onSecurityChange={refreshSessions} />
        </div>
        <div className="settings-col">
          <SessionsPanel refreshKey={sessionsKey} />
          <section className="panel settings-panel" aria-labelledby="appearance-title">
            <header className="panel-head">
              <div>
                <h2 id="appearance-title">Appearance</h2>
                <p className="panel-sub">The dashboard follows your system by default. This choice is saved in this browser.</p>
              </div>
            </header>
            <ThemeSwitch />
          </section>
          <AccountPanel />
          {user?.role === 'admin' && <InstancePanel />}
          {user?.role === 'admin' && <LegalPanel />}
          {user?.role === 'admin' && <BackupPanel />}
        </div>
      </div>
    </>
  );
}
