import { useState, type FormEvent } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';
import { Eye, EyeOff, KeyRound } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { ApiError, resetPassword } from '../api';
import { useTitle } from '../lib/auth';
import { validatePassword } from '../lib/validate';

export function ResetPage() {
  useTitle('Reset password');
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const token = params.get('token')?.trim() ?? '';
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [show, setShow] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const problem = validatePassword(password);
    if (problem) {
      setError(problem);
      return;
    }
    if (password !== confirm) {
      setError('The passwords do not match.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await resetPassword(token, password);
      navigate('/login', {
        replace: true,
        state: { notice: 'Your password was changed. Sign in again with your new password.' },
      });
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not reset the password. Try again.');
      setBusy(false);
    }
  };

  if (!token) {
    return (
      <AuthShell
        title="Link missing."
        lead="This reset link does not include a token. Open the newest link from your email, or ask for a new one."
        footer={
          <p>
            <Link to="/login">Back to sign in</Link>
          </p>
        }
      >
        <Link to="/forgot" className="btn btn-primary btn-block">
          Request a new link
        </Link>
      </AuthShell>
    );
  }

  return (
    <AuthShell
      title="Choose a new password."
      lead="Use at least 10 characters. Resetting signs out every browser, replaces your API token, and asks you to sign in again."
      footer={
        <p>
          <Link to="/forgot">Request a new link</Link> · <Link to="/login">Back to sign in</Link>
        </p>
      }
    >
      <form className="form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="reset-password">New password</label>
          <div className="input-wrap">
            <input
              id="reset-password"
              name="new-password"
              className="input"
              type={show ? 'text' : 'password'}
              autoComplete="new-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              data-autofocus
              autoFocus
              required
            />
            <button
              type="button"
              className="input-action"
              onClick={() => setShow((value) => !value)}
              aria-label={show ? 'Hide password' : 'Show password'}
              aria-pressed={show}
            >
              {show ? <EyeOff size={17} aria-hidden="true" /> : <Eye size={17} aria-hidden="true" />}
            </button>
          </div>
          <p className="hint">At least 10 characters. Do not reuse a password from another site.</p>
        </div>
        <div className="field">
          <label htmlFor="reset-confirm">Repeat new password</label>
          <input
            id="reset-confirm"
            name="confirm-password"
            className="input"
            type={show ? 'text' : 'password'}
            autoComplete="new-password"
            value={confirm}
            onChange={(event) => setConfirm(event.target.value)}
            required
          />
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <button type="submit" className="btn btn-primary btn-block" disabled={busy}>
          {busy ? <Spinner size={16} /> : <KeyRound size={16} aria-hidden="true" />}
          {busy ? 'Saving…' : 'Set new password'}
        </button>
      </form>
    </AuthShell>
  );
}
