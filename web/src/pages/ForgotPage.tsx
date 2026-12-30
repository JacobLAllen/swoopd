import { useState, type FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { KeyRound, Mail } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { ApiError, forgotPassword } from '../api';
import { useAuth, useTitle } from '../lib/auth';
import { validateEmail } from '../lib/validate';

export function ForgotPage() {
  useTitle('Forgot password');
  const { setup } = useAuth();
  const emailEnabled = setup?.emailEnabled ?? false;
  const [email, setEmail] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [sent, setSent] = useState(false);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const problem = validateEmail(email, true);
    if (problem) {
      setError(problem);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await forgotPassword(email.trim());
      setSent(true);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not send the reset email. Try again.');
    } finally {
      setBusy(false);
    }
  };

  if (!emailEnabled) {
    return (
      <AuthShell
        title="Email is off."
        lead="This server does not send email yet, so password resets by email are not available."
        footer={
          <p>
            Remembered it? <Link to="/login">Back to sign in</Link>
          </p>
        }
      >
        <p className="hint">
          Ask an administrator to reset your password in Users. If you are the administrator, set{' '}
          <span className="mono">SMTP_URL</span>, <span className="mono">SMTP_USERNAME</span>,{' '}
          <span className="mono">SMTP_PASSWORD</span>, and <span className="mono">MAIL_FROM</span> on the server, then
          restart it.
        </p>
        <Link to="/login" className="btn btn-primary btn-block">
          Back to sign in
        </Link>
      </AuthShell>
    );
  }

  if (sent) {
    return (
      <AuthShell
        title="Check your inbox."
        lead="If an account uses that address, a reset link is on its way. The link works once and expires in 1 hour."
        footer={
          <p>
            <Link to="/login">Back to sign in</Link>
          </p>
        }
      >
        <div className="auth-notice">
          <Mail size={18} aria-hidden="true" />
          <span>No message after a few minutes? Check the spam folder, then try again.</span>
        </div>
        <button type="button" className="btn btn-ghost btn-block" onClick={() => setSent(false)}>
          Send to a different address
        </button>
      </AuthShell>
    );
  }

  return (
    <AuthShell
      title="Forgot your password?"
      lead="Enter the email address on your account. We will send you a link to choose a new password."
      footer={
        <p>
          Remembered it? <Link to="/login">Back to sign in</Link>
        </p>
      }
    >
      <form className="form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="forgot-email">Email</label>
          <input
            id="forgot-email"
            name="email"
            className="input"
            type="email"
            autoComplete="email"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="you@example.com"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            data-autofocus
            autoFocus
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
          {busy ? 'Sending…' : 'Send reset link'}
        </button>
      </form>
    </AuthShell>
  );
}
