import { useState, type FormEvent } from 'react';
import { Link, useLocation, useNavigate } from 'react-router-dom';
import { Eye, EyeOff, LogIn, ShieldCheck } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { login, loginTwoFactor, ApiError } from '../api';
import { useAuth, useTitle } from '../lib/auth';

export function LoginPage() {
  useTitle('Sign in');
  const { setup, signIn } = useAuth();
  const emailEnabled = setup?.emailEnabled ?? false;
  const navigate = useNavigate();
  const location = useLocation();
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [challenge, setChallenge] = useState<string | null>(null);
  const [code, setCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const from = (location.state as { from?: string } | null)?.from;
  const notice = (location.state as { notice?: string } | null)?.notice;
  const target = from && from.startsWith('/dashboard') ? from : '/dashboard';
  const verifying = challenge !== null;

  const resetChallenge = () => {
    setChallenge(null);
    setCode('');
    setError(null);
  };

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (verifying) {
      if (!challenge || !code.trim()) {
        setError('Enter the code from your authenticator app or a recovery code.');
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const result = await loginTwoFactor(challenge, code.trim());
        signIn(result.user);
        navigate(target, { replace: true });
      } catch (caught) {
        setError(caught instanceof ApiError ? caught.message : 'Could not verify the code. Try again.');
        setBusy(false);
      }
      return;
    }
    if (!username.trim() || !password) {
      setError('Enter your username and password.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await login(username.trim(), password);
      if (result.twoFactorRequired) {
        setChallenge(result.challenge);
        setCode('');
        setBusy(false);
        return;
      }
      signIn(result.user);
      navigate(target, { replace: true });
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not sign in. Try again.');
      setBusy(false);
    }
  };

  return (
    <AuthShell
      title={verifying ? 'One more step.' : 'Welcome back.'}
      lead={
        verifying
          ? 'Enter the 6-digit code from your authenticator app, or one of your recovery codes.'
          : 'Sign in to upload, organize, and share your files.'
      }
      footer={
        setup?.registrationEnabled ? (
          <p>
            New here? <Link to="/register">Create an account</Link>
          </p>
        ) : setup?.inviteRegistrationEnabled ? (
          <p>
            Have an invite code? <Link to="/register">Create an account</Link>
          </p>
        ) : (
          <p>Registration is closed on this instance. Ask an admin for an account.</p>
        )
      }
    >
      <form className="form" onSubmit={onSubmit} noValidate>
        {notice && !verifying && (
          <div className="auth-notice" role="status">
            <span>{notice}</span>
          </div>
        )}
        {verifying ? (
          <div className="field">
            <label htmlFor="login-code">Authentication code</label>
            <input
              id="login-code"
              name="code"
              className="input mono"
              autoComplete="one-time-code"
              autoCapitalize="characters"
              spellCheck={false}
              placeholder="123456 or recovery code"
              value={code}
              onChange={(event) => setCode(event.target.value)}
              data-autofocus
              autoFocus
              required
            />
            <p className="hint">Recovery codes work once each. Signed in for {username.trim() || 'your account'}.</p>
          </div>
        ) : (
          <>
            <div className="field">
              <label htmlFor="login-username">Username</label>
              <input
                id="login-username"
                name="username"
                className="input"
                autoComplete="username"
                autoCapitalize="none"
                spellCheck={false}
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                data-autofocus
                required
              />
            </div>
            <div className="field">
              <div className="label-row">
                <label htmlFor="login-password">Password</label>
                {emailEnabled && (
                  <Link to="/forgot" className="label-link">
                    Forgot password?
                  </Link>
                )}
              </div>
              <div className="input-wrap">
                <input
                  id="login-password"
                  name="password"
                  className="input"
                  type={showPassword ? 'text' : 'password'}
                  autoComplete="current-password"
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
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
            </div>
          </>
        )}
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <button type="submit" className="btn btn-primary btn-block" disabled={busy}>
          {busy ? <Spinner size={16} /> : verifying ? <ShieldCheck size={16} aria-hidden="true" /> : <LogIn size={16} aria-hidden="true" />}
          {busy ? 'Signing in…' : verifying ? 'Verify and sign in' : 'Sign in'}
        </button>
        {verifying && (
          <button type="button" className="btn btn-ghost btn-block" onClick={resetChallenge} disabled={busy}>
            Use a different account
          </button>
        )}
      </form>
    </AuthShell>
  );
}
