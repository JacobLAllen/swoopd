import { useRef, useState } from 'react';
import { DatabaseBackup, Download, RotateCcw, ShieldAlert, UploadCloud } from 'lucide-react';
import { Spinner } from '../../components/Bits';
import { ConfirmIdentityDialog } from '../../components/ConfirmIdentityDialog';
import { ApiError, downloadBackup, importBackup, type BackupImportResult } from '../../api';
import { useAuth } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { formatBytes, formatNumber } from '../../lib/format';

/**
 * Export and import the whole data folder. Used in Settings (admin) and on
 * the System page.
 */
export function BackupPanel() {
  const { user } = useAuth();
  const { notify } = useToast();
  const [confirmAction, setConfirmAction] = useState<'export' | 'restore' | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const [progress, setProgress] = useState(0);
  const [restoreError, setRestoreError] = useState<string | null>(null);
  const [result, setResult] = useState<BackupImportResult | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const runExport = async (confirmToken: string) => {
    if (exporting) return;
    setExporting(true);
    setExportError(null);
    try {
      const { blob, filename } = await downloadBackup(confirmToken);
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = filename;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 4000);
      notify(`Backup downloaded (${formatBytes(blob.size)}).`, 'ok');
    } catch (caught) {
      setExportError(caught instanceof ApiError ? caught.message : 'Could not create the backup. Try again.');
    } finally {
      setExporting(false);
    }
  };

  const runRestore = async (confirmToken: string) => {
    if (!file || restoring) return;
    setRestoring(true);
    setRestoreError(null);
    setProgress(0);
    try {
      const outcome = await importBackup(file, confirmToken, setProgress);
      setResult(outcome);
      notify('Backup restored. Sign in again to continue.', 'ok');
      window.setTimeout(() => {
        window.location.assign('/login');
      }, 2200);
    } catch (caught) {
      setRestoreError(caught instanceof ApiError ? caught.message : 'Could not restore the backup. Try again.');
      setRestoring(false);
    }
  };

  return (
    <section className="panel settings-panel backup-panel" aria-labelledby="backup-title">
      <header className="panel-head">
        <div>
          <h2 id="backup-title">
            <DatabaseBackup size={17} aria-hidden="true" /> Backup &amp; restore
          </h2>
          <p className="panel-sub">
            Export the data folder as one archive, or restore an archive on this server.
          </p>
        </div>
      </header>

      <div className="backup-grid">
        <div className="backup-card">
          <h3>
            <Download size={16} aria-hidden="true" /> Export
          </h3>
          <p>
            One <span className="mono">.tar</span> file with a database snapshot, every upload, thumbnails,
            bio images, and the signing key.
          </p>
          {exportError && (
            <p className="form-error" role="alert">
              {exportError}
            </p>
          )}
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => {
              setExportError(null);
              setConfirmAction('export');
            }}
            disabled={exporting}
          >
            {exporting ? <Spinner size={16} /> : <Download size={16} aria-hidden="true" />}
            {exporting ? 'Building archive…' : 'Download backup'}
          </button>
        </div>

        <div className="backup-card">
          <h3>
            <UploadCloud size={16} aria-hidden="true" /> Import
          </h3>
          <p>
            Pick a Swoopd backup (<span className="mono">.tar</span>). Every account, file, link, bio page, and
            setting is replaced.
          </p>

          {result ? (
            <div className="backup-result" role="status">
              <strong>Restore complete.</strong>
              <p>
                {formatNumber(result.users)} account{result.users === 1 ? '' : 's'} · {formatNumber(result.files)} file
                {result.files === 1 ? '' : 's'} · {formatNumber(result.urls)} short link{result.urls === 1 ? '' : 's'} ·{' '}
                {formatNumber(result.bioPages)} bio page{result.bioPages === 1 ? '' : 's'}
              </p>
              <p>Everyone was signed out. Taking you to sign in…</p>
            </div>
          ) : (
            <>
              <div className="backup-file">
                <input
                  ref={inputRef}
                  type="file"
                  accept=".tar,application/x-tar"
                  className="sr-only"
                  tabIndex={-1}
                  aria-label="Backup file"
                  onChange={(event) => {
                    setFile(event.target.files?.[0] ?? null);
                    setConfirming(false);
                    setRestoreError(null);
                  }}
                  disabled={restoring}
                />
                <button
                  type="button"
                  className="btn btn-ghost"
                  onClick={() => inputRef.current?.click()}
                  disabled={restoring}
                >
                  <UploadCloud size={16} aria-hidden="true" />
                  {file ? 'Choose another file' : 'Choose backup file'}
                </button>
                <span className="backup-file-name">
                  {file ? `${file.name} · ${formatBytes(file.size)}` : 'No file selected'}
                </span>
              </div>

              {file && !confirming && !restoring && (
                <button
                  type="button"
                  className="btn btn-danger"
                  onClick={() => setConfirming(true)}
                  disabled={restoring}
                >
                  <RotateCcw size={16} aria-hidden="true" /> Restore backup
                </button>
              )}

              {confirming && !restoring && (
                <div className="backup-confirm" role="alert">
                  <p>
                    <ShieldAlert size={16} aria-hidden="true" />
                    This replaces everything on this server and signs out every account. This cannot be undone.
                  </p>
                  <div className="backup-confirm-actions">
                    <button
                      type="button"
                      className="btn btn-danger"
                      onClick={() => {
                        setRestoreError(null);
                        setConfirmAction('restore');
                      }}
                    >
                      Restore now
                    </button>
                    <button type="button" className="btn btn-ghost" onClick={() => setConfirming(false)}>
                      Cancel
                    </button>
                  </div>
                </div>
              )}

              {restoring && (
                <div className="backup-progress" role="status">
                  <div className="backup-bar" aria-hidden="true">
                    <span style={{ width: `${progress}%` }} />
                  </div>
                  <span>{progress < 100 ? `Uploading… ${progress}%` : 'Restoring on the server…'}</span>
                </div>
              )}

              {restoreError && (
                <p className="form-error" role="alert">
                  {restoreError}
                </p>
              )}
            </>
          )}
        </div>
      </div>

      <p className="hint backup-note">
        A backup holds password hashes and sessions, so keep it private. A restore keeps this server&apos;s
        configuration and <span className="mono">secret.key</span>.
      </p>

      <ConfirmIdentityDialog
        open={confirmAction !== null}
        onClose={() => setConfirmAction(null)}
        title={confirmAction === 'restore' ? 'Restore this backup?' : 'Download a full backup?'}
        description={
          confirmAction === 'restore'
            ? 'This replaces every account, file, link, and setting on this server, and signs everyone out. This cannot be undone.'
            : 'This archive holds every file, password hash, session, API token, and the signing key. Keep it private.'
        }
        confirmLabel={confirmAction === 'restore' ? 'Restore backup' : 'Download backup'}
        tone={confirmAction === 'restore' ? 'danger' : 'primary'}
        twoFactorEnabled={user?.twoFactorEnabled ?? false}
        onToken={(token) => {
          if (confirmAction === 'restore') void runRestore(token);
          else if (confirmAction === 'export') void runExport(token);
        }}
      />
    </section>
  );
}
