import { useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { ArrowLeft, ArrowRight, Check, Eye, EyeOff, Rocket } from 'lucide-react';
import { AuthShell } from './AuthShell';
import { Spinner } from '../components/Bits';
import { ApiError, createSetup } from '../api';
import { useAuth, useTitle } from '../lib/auth';
import { validateEmail, validatePassword, validateUsername } from '../lib/validate';

type Step = 1 | 2 | 3;

const STEP_LABELS = ['Instance', 'Admin account', 'Preferences'];

const STEP_COPY: Record<Step, { title: string; lead: string }> = {
  1: {
    title: 'Set up your Swoopd.',
    lead: 'Three short steps and this server is ready. Nothing leaves this machine.',
  },
  2: {
    title: 'Create the admin account.',
    lead: 'The admin owns this server. It can manage accounts, settings, and backups.',
  },
  3: {
    title: 'Pick your defaults.',
    lead: 'One last choice, then your dashboard is ready.',
  },
};

function passwordStrength(value: string): { score: 0 | 1 | 2 | 3 | 4; label: string } {
  if (!value) return { score: 0, label: '' };
  let points = 0;
  if (value.length >= 10) points += 1;
  if (value.length >= 12) points += 1;
  if (/[a-z]/.test(value) && /[A-Z]/.test(value)) points += 1;
  if (/\d/.test(value)) points += 1;
  if (/[^A-Za-z0-9]/.test(value)) points += 1;
  if (points <= 1) return { score: 1, label: 'Weak' };
  if (points === 2) return { score: 2, label: 'Fair' };
  if (points === 3) return { score: 3, label: 'Good' };
  return { score: 4, label: 'Strong' };
}

export function SetupPage() {
  useTitle('Set up');
  const { signIn, refreshSetup } = useAuth();
  const navigate = useNavigate();
  const [step, setStep] = useState<Step>(1);
  const [instanceName, setInstanceName] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [registration, setRegistration] = useState(true);
  const [contactEmail, setContactEmail] = useState('');
  const [touched, setTouched] = useState({ username: false, password: false, confirm: false });
  const [error, setError] = useState<string | null>(null);
  const [again, setAgain] = useState(false);
  const [busy, setBusy] = useState(false);

  const usernameError = validateUsername(username);
  const passwordError = validatePassword(password);
  const confirmError = confirm ? (confirm !== password ? 'The passwords do not match.' : null) : 'Repeat your password.';
  const accountOk = usernameError === null && passwordError === null && confirm.length > 0 && confirm === password;
  const strength = passwordStrength(password);
  const copy = STEP_COPY[step];

  const touchAccount = () => setTouched({ username: true, password: true, confirm: true });

  const goNext = () => {
    setError(null);
    if (step === 1) {
      if (instanceName.trim().length > 60) {
        setError('Instance name must be 60 characters or fewer.');
        return;
      }
      setStep(2);
      return;
    }
    if (step === 2) {
      touchAccount();
      if (!accountOk) return;
      setStep(3);
    }
  };

  const finish = async () => {
    if (busy) return;
    touchAccount();
    if (!accountOk) {
      setStep(2);
      return;
    }
    const emailProblem = validateEmail(contactEmail, true);
    if (emailProblem) {
      setStep(3);
      setError(emailProblem);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await createSetup(
        username.trim(),
        password,
        instanceName,
        registration,
        contactEmail.trim() || undefined,
      );
      signIn(result.user);
      await refreshSetup();
      navigate('/dashboard', { replace: true });
    } catch (caught) {
      if (caught instanceof ApiError) {
        setError(caught.message);
        if (caught.status === 409) setAgain(true);
      } else {
        setError('Could not finish setup. Try again.');
      }
      setBusy(false);
    }
  };

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (step === 3) {
      void finish();
    } else {
      goNext();
    }
  };

  return (
    <AuthShell
      title={copy.title}
      lead={copy.lead}
      footer={
        <p>
          Already set up? <Link to="/login">Sign in</Link>
        </p>
      }
    >
      <ol className="setup-steps" aria-label="Setup progress">
        {STEP_LABELS.map((label, index) => {
          const number = (index + 1) as Step;
          const state = number < step ? 'done' : number === step ? 'current' : 'todo';
          return (
            <li
              key={label}
              className={`setup-step is-${state}`}
              aria-current={number === step ? 'step' : undefined}
            >
              <span className="setup-step-num" aria-hidden="true">
                {state === 'done' ? <Check size={13} /> : number}
              </span>
              <span className="setup-step-label">
                <span className="sr-only">Step {number} of 3: </span>
                {label}
              </span>
            </li>
          );
        })}
      </ol>

      <form className="form setup-form" onSubmit={onSubmit} noValidate>
        {step === 1 && (
          <div className="setup-panel" key="step-1">
            <div className="field">
              <label htmlFor="setup-instance">Instance name</label>
              <input
                id="setup-instance"
                name="instance"
                className="input"
                placeholder="Swoopd"
                maxLength={60}
                value={instanceName}
                onChange={(event) => setInstanceName(event.target.value)}
                data-autofocus
                autoFocus
              />
              <p className="hint">
                Shown in the dashboard, the page title, and your public bio pages. Leave empty for “Swoopd”.
              </p>
            </div>
            <ul className="setup-points">
              <li>Your database, uploads, and signing key live in one data folder.</li>
              <li>No external accounts, no telemetry, no cloud storage.</li>
              <li>You can change every setting later in the dashboard.</li>
            </ul>
          </div>
        )}

        {step === 2 && (
          <div className="setup-panel" key="step-2">
            <div className="field">
              <label htmlFor="setup-username">Admin username</label>
              <input
                id="setup-username"
                name="username"
                className="input"
                autoComplete="username"
                autoCapitalize="none"
                spellCheck={false}
                value={username}
                onChange={(event) => setUsername(event.target.value)}
                onBlur={() => setTouched((value) => ({ ...value, username: true }))}
                aria-invalid={touched.username && usernameError ? true : undefined}
                aria-describedby={touched.username && usernameError ? 'setup-username-error' : undefined}
                autoFocus
                required
              />
              {touched.username && usernameError && (
                <p className="field-error" id="setup-username-error">
                  {usernameError}
                </p>
              )}
            </div>
            <div className="field">
              <label htmlFor="setup-password">Password</label>
              <div className="input-wrap">
                <input
                  id="setup-password"
                  name="new-password"
                  className="input"
                  type={showPassword ? 'text' : 'password'}
                  autoComplete="new-password"
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                  onBlur={() => setTouched((value) => ({ ...value, password: true }))}
                  aria-invalid={touched.password && passwordError ? true : undefined}
                  aria-describedby={
                    touched.password && passwordError ? 'setup-password-error' : 'setup-password-hint'
                  }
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
              {password && (
                <div className="pw-meter" data-score={strength.score} aria-hidden="true">
                  <span />
                  <span />
                  <span />
                  <span />
                </div>
              )}
              {touched.password && passwordError ? (
                <p className="field-error" id="setup-password-error">
                  {passwordError}
                </p>
              ) : (
                <p className="hint" id="setup-password-hint">
                  {password
                    ? `Strength: ${strength.label}. Use 12 or more characters with letters, numbers, and symbols.`
                    : 'At least 10 characters. Stored as an Argon2 hash.'}
                </p>
              )}
            </div>
            <div className="field">
              <label htmlFor="setup-confirm">Repeat password</label>
              <input
                id="setup-confirm"
                name="confirm-password"
                className="input"
                type={showPassword ? 'text' : 'password'}
                autoComplete="new-password"
                value={confirm}
                onChange={(event) => setConfirm(event.target.value)}
                onBlur={() => setTouched((value) => ({ ...value, confirm: true }))}
                aria-invalid={touched.confirm && confirmError ? true : undefined}
                aria-describedby={touched.confirm && confirmError ? 'setup-confirm-error' : undefined}
                required
              />
              {touched.confirm && confirmError && (
                <p className="field-error" id="setup-confirm-error">
                  {confirmError}
                </p>
              )}
            </div>
          </div>
        )}

        {step === 3 && (
          <div className="setup-panel" key="step-3">
            <dl className="setup-summary">
              <div>
                <dt>Instance name</dt>
                <dd>{instanceName.trim() || 'Swoopd'}</dd>
              </div>
              <div>
                <dt>Admin account</dt>
                <dd>{username.trim()}</dd>
              </div>
            </dl>
            <label className="check setup-check">
              <input
                type="checkbox"
                checked={registration}
                onChange={(event) => setRegistration(event.target.checked)}
              />
              <span>
                Allow new accounts to register from the sign-in page
                <span className="hint">
                  On by default for a hosted server, so users can create their own accounts. You can change it later in Settings.
                </span>
              </span>
            </label>
            <div className="field">
              <label htmlFor="setup-contact">Contact email</label>
              <input
                id="setup-contact"
                name="contact-email"
                className="input"
                type="email"
                autoComplete="email"
                autoCapitalize="none"
                spellCheck={false}
                placeholder="help@example.com"
                value={contactEmail}
                onChange={(event) => setContactEmail(event.target.value)}
                required
              />
              <p className="hint">
                Shown on the Terms, Privacy, and contact pages so visitors can send support, abuse, or privacy
                requests. You can edit the legal pages later in Settings.
              </p>
            </div>
          </div>
        )}

        {error && (
          <p className="form-error" role="alert">
            {error}
            {again && (
              <>
                {' '}
                <Link to="/login">Go to sign in</Link>
              </>
            )}
          </p>
        )}

        <div className="setup-actions">
          {step > 1 && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => {
                setError(null);
                setStep((value) => (value === 3 ? 2 : 1));
              }}
              disabled={busy}
            >
              <ArrowLeft size={16} aria-hidden="true" /> Back
            </button>
          )}
          {step < 3 ? (
            <button type="submit" className="btn btn-primary setup-next">
              Continue <ArrowRight size={16} aria-hidden="true" />
            </button>
          ) : (
            <button type="submit" className="btn btn-primary setup-next" disabled={busy}>
              {busy ? <Spinner size={16} /> : <Rocket size={16} aria-hidden="true" />}
              {busy ? 'Creating the admin account…' : 'Finish setup'}
            </button>
          )}
        </div>
        <p className="hint setup-count">Step {step} of 3</p>
      </form>
    </AuthShell>
  );
}
