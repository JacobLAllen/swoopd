import { useEffect, useRef, useState } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import { BadgeCheck, MailWarning } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { ApiError, verifyEmail } from '../api';
import { useAuth, useTitle } from '../lib/auth';

type VerifyState = 'checking' | 'ok' | 'error';

export function VerifyEmailPage() {
  useTitle('Verify email');
  const { user, refreshUser } = useAuth();
  const [params] = useSearchParams();
  const token = params.get('token')?.trim() ?? '';
  const [state, setState] = useState<VerifyState>(token ? 'checking' : 'error');
  const [error, setError] = useState<string | null>(
    token ? null : 'This link is missing its token. Open the newest link from your email.',
  );
  // StrictMode runs effects twice in development; the token works only once.
  const started = useRef(false);

  useEffect(() => {
    if (!token || started.current) return;
    started.current = true;
    verifyEmail(token)
      .then(() => {
        setState('ok');
        void refreshUser();
      })
      .catch((caught) => {
        setError(caught instanceof ApiError ? caught.message : 'Could not verify this email link. Try again.');
        setState('error');
      });
  }, [token, refreshUser]);

  if (state === 'checking') {
    return (
      <AuthShell title="Checking your link." lead="Hold on a moment while we verify this email address.">
        <div className="auth-notice">
          <Spinner size={18} />
          <span>Verifying…</span>
        </div>
      </AuthShell>
    );
  }

  if (state === 'ok') {
    return (
      <AuthShell
        title="Email verified."
        lead="Your email address is confirmed. Password resets and account messages can reach you now."
        footer={
          <p>
            <Link to="/">Back to home</Link>
          </p>
        }
      >
        <div className="auth-notice">
          <BadgeCheck size={18} aria-hidden="true" />
          <span>You can change your email at any time under Settings.</span>
        </div>
        <Link to={user ? '/dashboard/settings' : '/login'} className="btn btn-primary btn-block">
          {user ? 'Open Settings' : 'Sign in'}
        </Link>
      </AuthShell>
    );
  }

  return (
    <AuthShell
      title="Link not valid."
      lead={error ?? 'This verification link is invalid or has expired.'}
      footer={
        <p>
          <Link to="/login">Back to sign in</Link>
        </p>
      }
    >
      <div className="auth-notice">
        <MailWarning size={18} aria-hidden="true" />
        <span>Links work once and expire after 24 hours. Sign in and open Settings → Email to send a new one.</span>
      </div>
      <Link to={user ? '/dashboard/settings' : '/login'} className="btn btn-primary btn-block">
        {user ? 'Open Settings' : 'Sign in'}
      </Link>
    </AuthShell>
  );
}
