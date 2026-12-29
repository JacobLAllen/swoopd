import { useEffect, useState, type FormEvent } from 'react';
import { Eye, EyeOff, KeyRound, Laptop, LogOut, RefreshCw, Save, ShieldCheck } from 'lucide-react';
import { PageHead } from './PageHead';
import { BackupPanel } from './BackupPanel';
import { CopyButton } from '../../components/CopyButton';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import { ThemeSwitch } from '../../components/ThemeSwitch';
import {
  ApiError,
  disableTwoFactor,
  enableTwoFactor,
  getServerSettings,
  listSessions,
  revokeOtherSessions,
  revokeSession,
  setupTwoFactor,
  updateMe,
  updateServerSettings,
  type ServerSettings,
  type SessionItem,
  type TwoFactorSetup,
} from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { formatBytes, formatDate, formatDateTime, formatNumber } from '../../lib/format';
import { validatePassword, validateUsername } from '../../lib/validate';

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

export function SettingsPage() {
  useTitle('Settings');
  const { user } = useAuth();
  const [sessionsKey, setSessionsKey] = useState(0);
  const refreshSessions = () => setSessionsKey((value) => value + 1);
  return (
    <>
      <PageHead title="Settings" sub="Your profile, password, two-factor login, active sessions, theme, backups, and the instance itself." />
      <div className="settings-grid">
        <div className="settings-col">
          <ProfilePanel />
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
          {user?.role === 'admin' && <InstancePanel />}
          {user?.role === 'admin' && <BackupPanel />}
        </div>
      </div>
    </>
  );
}
