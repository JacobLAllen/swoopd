import { useEffect, useId, useState, type FormEvent, type KeyboardEvent, type ReactNode } from 'react';
import { Eye, EyeOff, ShieldCheck } from 'lucide-react';
import { Modal } from './Modal';
import { Spinner } from './Bits';
import { ApiError, confirmIdentity } from '../api';

interface ConfirmIdentityDialogProps {
  open: boolean;
  title: string;
  description: ReactNode;
  confirmLabel: string;
  tone?: 'primary' | 'danger';
  twoFactorEnabled: boolean;
  onToken: (confirmToken: string) => void;
  onClose: () => void;
}

/**
 * Ask for the signed-in user's password again, plus a fresh authenticator code
 * when 2FA is on, then pass the short-lived confirmation token to `onToken`.
 */
export function ConfirmIdentityDialog({
  open,
  title,
  description,
  confirmLabel,
  tone = 'primary',
  twoFactorEnabled,
  onToken,
  onClose,
}: ConfirmIdentityDialogProps) {
  const formId = useId();
  const passwordId = useId();
  const codeId = useId();
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // The cached user can be stale when 2FA changed in another tab. The server
  // still enforces it, so switch to code mode when it asks for a code.
  const [codeRequired, setCodeRequired] = useState(false);
  const needsCode = twoFactorEnabled || codeRequired;

  useEffect(() => {
    if (!open) return;
    setPassword('');
    setCode('');
    setShowPassword(false);
    setError(null);
    setBusy(false);
    setCodeRequired(false);
  }, [open]);

  const close = () => {
    if (!busy) onClose();
  };

  const submitOnEnter = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== 'Enter') return;
    event.preventDefault();
    event.currentTarget.form?.requestSubmit();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!password) {
      setError('Enter your current password.');
      return;
    }
    const trimmedCode = code.trim();
    if (needsCode && !/^\d{6}$/.test(trimmedCode)) {
      setError('Enter the 6-digit code from your authenticator app.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await confirmIdentity(password, needsCode ? trimmedCode : undefined);
      setBusy(false);
      onToken(result.confirmToken);
      onClose();
    } catch (caught) {
      const message = caught instanceof ApiError ? caught.message : 'Could not confirm your identity. Try again.';
      if (caught instanceof ApiError && !needsCode && /authenticator/i.test(message)) {
        setCodeRequired(true);
        setCode('');
      }
      setError(message);
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={title}
      description={description}
      size="sm"
      footer={
        <>
          <button type="button" className="btn btn-ghost" onClick={close} disabled={busy}>
            Cancel
          </button>
          <button
            type="submit"
            form={formId}
            className={`btn ${tone === 'danger' ? 'btn-danger' : 'btn-primary'}`}
            disabled={busy}
          >
            {busy ? <Spinner size={16} /> : <ShieldCheck size={16} aria-hidden="true" />}
            {busy ? 'Checking…' : confirmLabel}
          </button>
        </>
      }
    >
      <form id={formId} className="form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor={passwordId}>Your password</label>
          <div className="input-wrap">
            <input
              id={passwordId}
              className="input"
              type={showPassword ? 'text' : 'password'}
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              onKeyDown={submitOnEnter}
              data-autofocus
              aria-invalid={error && /password/i.test(error) ? true : undefined}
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
        {needsCode ? (
          <div className="field">
            <label htmlFor={codeId}>Authenticator code</label>
            <input
              id={codeId}
              className="input mono"
              inputMode="numeric"
              autoComplete="one-time-code"
              placeholder="6-digit code"
              maxLength={6}
              value={code}
              onChange={(event) => setCode(event.target.value.replace(/[^0-9]/g, '').slice(0, 6))}
              onKeyDown={submitOnEnter}
              aria-invalid={error && /code|authenticator/i.test(error) ? true : undefined}
              required
            />
            <p className="hint">Enter the current 6-digit code from your authenticator app. Each code works once.</p>
          </div>
        ) : (
          <p className="hint">Two-factor authentication is off for your account, so your password is enough.</p>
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
