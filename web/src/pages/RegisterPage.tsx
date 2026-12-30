import { useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { Eye, EyeOff, UserPlus } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { ApiError, register } from '../api';
import { useAuth, useTitle } from '../lib/auth';
import { validateEmail, validatePassword, validateUsername } from '../lib/validate';

export function RegisterPage() {
  useTitle('Create account');
  const { setup, signIn } = useAuth();
  const navigate = useNavigate();
  const [username, setUsername] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [invite, setInvite] = useState('');
  const [accepted, setAccepted] = useState(false);
  const [showPassword, setShowPassword] = useState(false);
  const [touched, setTouched] = useState({
    username: false,
    email: false,
    password: false,
    confirm: false,
    invite: false,
    terms: false,
  });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const inviteOnly = setup ? !setup.registrationEnabled : false;
  const usernameError = validateUsername(username);
  const passwordError = validatePassword(password);
  const confirmError = confirm && confirm !== password ? 'The passwords do not match.' : confirm ? null : 'Repeat your password.';
  const inviteError = inviteOnly && !invite.trim() ? 'Enter your invite code.' : null;
  const emailError = validateEmail(email);
  const termsError = accepted ? null : 'You must accept the Terms of Service and Privacy Policy.';
  const usernameOk = usernameError === null;
  const passwordOk = passwordError === null;
  const confirmOk = confirm.length > 0 && confirm === password;
  const inviteOk = inviteError === null;
  const emailOk = emailError === null;
  const termsOk = termsError === null;

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setTouched({ username: true, email: true, password: true, confirm: true, invite: true, terms: true });
    if (busy || !usernameOk || !emailOk || !passwordOk || !confirmOk || !inviteOk || !termsOk) return;
    setBusy(true);
    setError(null);
    try {
      const result = await register(
        username.trim(),
        password,
        inviteOnly ? invite.trim() : undefined,
        email.trim() || undefined,
        accepted,
      );
      signIn(result.user);
      navigate('/dashboard', { replace: true });
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not create the account. Try again.');
      setBusy(false);
    }
  };

  return (
    <AuthShell
      title="Create your account."
      lead={
        inviteOnly
          ? 'This instance is invite-only. Enter your invite code, then pick a username and a password with at least 10 characters.'
          : 'Create your Swoopd account. Pick a username and a password with at least 10 characters.'
      }
      footer={
        <p>
          Already have an account? <Link to="/login">Sign in</Link>
        </p>
      }
    >
      <form className="form" onSubmit={onSubmit} noValidate>
        {inviteOnly && (
          <div className="field">
            <label htmlFor="register-invite">Invite code</label>
            <input
              id="register-invite"
              name="invite"
              className="input mono"
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              placeholder="Paste the code from your admin"
              value={invite}
              onChange={(event) => setInvite(event.target.value)}
              onBlur={() => setTouched((value) => ({ ...value, invite: true }))}
              aria-invalid={touched.invite && inviteError ? true : undefined}
              aria-describedby={touched.invite && inviteError ? 'register-invite-error' : undefined}
              data-autofocus
              required
            />
            {touched.invite && inviteError && (
              <p className="field-error" id="register-invite-error">
                {inviteError}
              </p>
            )}
          </div>
        )}
        <div className="field">
          <label htmlFor="register-username">Username</label>
          <input
            id="register-username"
            name="username"
            className="input"
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            value={username}
            onChange={(event) => setUsername(event.target.value)}
            onBlur={() => setTouched((value) => ({ ...value, username: true }))}
            aria-invalid={touched.username && usernameError ? true : undefined}
            aria-describedby={touched.username && usernameError ? 'register-username-error' : undefined}
            data-autofocus={!inviteOnly ? true : undefined}
            required
          />
          {touched.username && usernameError && (
            <p className="field-error" id="register-username-error">
              {usernameError}
            </p>
          )}
        </div>
        <div className="field">
          <label htmlFor="register-email">
            Email <span className="optional">(optional)</span>
          </label>
          <input
            id="register-email"
            name="email"
            className="input"
            type="email"
            autoComplete="email"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="you@example.com"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            onBlur={() => setTouched((value) => ({ ...value, email: true }))}
            aria-invalid={touched.email && emailError ? true : undefined}
            aria-describedby={touched.email && emailError ? 'register-email-error' : 'register-email-hint'}
          />
          {touched.email && emailError ? (
            <p className="field-error" id="register-email-error">
              {emailError}
            </p>
          ) : (
            <p className="hint" id="register-email-hint">
              Used for password resets. You can add or change it later in Settings.
            </p>
          )}
        </div>
        <div className="field">
          <label htmlFor="register-password">Password</label>
          <div className="input-wrap">
            <input
              id="register-password"
              name="new-password"
              className="input"
              type={showPassword ? 'text' : 'password'}
              autoComplete="new-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              onBlur={() => setTouched((value) => ({ ...value, password: true }))}
              aria-invalid={touched.password && passwordError ? true : undefined}
              aria-describedby={touched.password && passwordError ? 'register-password-error' : 'register-password-hint'}
              required
            />
            <button
              type="button"
              className="input-action"
              onClick={() => setShowPassword((value) => !value)}
              aria-label={showPassword ? 'Hide password' : 'Show password'}
              aria-pressed={showPassword}
            >
              {showPassword ? <EyeOff size={17} aria-hidden="true" /> : <Eye size={17} aria-hidden="true" />}
            </button>
          </div>
          {touched.password && passwordError ? (
            <p className="field-error" id="register-password-error">
              {passwordError}
            </p>
          ) : (
            <p className="hint" id="register-password-hint">
              At least 10 characters. Do not reuse a password from another site.
            </p>
          )}
        </div>
        <div className="field">
          <label htmlFor="register-confirm">Repeat password</label>
          <input
            id="register-confirm"
            name="confirm-password"
            className="input"
            type={showPassword ? 'text' : 'password'}
            autoComplete="new-password"
            value={confirm}
            onChange={(event) => setConfirm(event.target.value)}
            onBlur={() => setTouched((value) => ({ ...value, confirm: true }))}
            aria-invalid={touched.confirm && confirmError ? true : undefined}
            aria-describedby={touched.confirm && confirmError ? 'register-confirm-error' : undefined}
            required
          />
          {touched.confirm && confirmError && (
            <p className="field-error" id="register-confirm-error">
              {confirmError}
            </p>
          )}
        </div>
        <div className="field">
          <label className="check auth-check">
            <input
              type="checkbox"
              checked={accepted}
              onChange={(event) => {
                setAccepted(event.target.checked);
                setTouched((value) => ({ ...value, terms: true }));
              }}
              onBlur={() => setTouched((value) => ({ ...value, terms: true }))}
              aria-invalid={touched.terms && termsError ? true : undefined}
              aria-describedby={touched.terms && termsError ? 'register-terms-error' : undefined}
              required
            />
            <span>
              I agree to the{' '}
              <Link to="/terms" target="_blank" rel="noreferrer">
                Terms of Service
              </Link>{' '}
              and{' '}
              <Link to="/privacy" target="_blank" rel="noreferrer">
                Privacy Policy
              </Link>
              .
            </span>
          </label>
          {touched.terms && termsError && (
            <p className="field-error" id="register-terms-error">
              {termsError}
            </p>
          )}
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <button type="submit" className="btn btn-primary btn-block" disabled={busy}>
          {busy ? <Spinner size={16} /> : <UserPlus size={16} aria-hidden="true" />}
          {busy ? 'Creating account…' : 'Create account'}
        </button>
      </form>
    </AuthShell>
  );
}
