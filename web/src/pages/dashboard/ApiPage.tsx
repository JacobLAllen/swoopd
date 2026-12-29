import { useMemo, useState } from 'react';
import { Download, Eye, EyeOff, KeyRound, RefreshCw } from 'lucide-react';
import { PageHead } from './PageHead';
import { ConfirmIdentityDialog } from '../../components/ConfirmIdentityDialog';
import { Spinner } from '../../components/Bits';
import { CopyButton } from '../../components/CopyButton';
import { ApiError, getToken, rotateToken } from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';
import { downloadText } from '../../lib/format';

const HEADERS = [
  ['X-Swoopd-Password', 'Require a password to view the upload'],
  ['X-Swoopd-Deletes-At', 'Expiry date as ISO-8601, or a relative duration such as 7d'],
  ['X-Swoopd-Max-Views', 'Delete after this many views'],
  ['X-Swoopd-Folder', 'Folder ID to upload into'],
  ['X-Swoopd-No-Json', 'Return plain URLs, one per line'],
];

const ENDPOINTS = [
  ['POST', '/api/upload', 'Upload one or more files'],
  ['GET', '/api/user/files', 'List, search, and filter files'],
  ['PATCH', '/api/user/files/{id}', 'Update name, folder, tags, expiry, password, view limit'],
  ['DELETE', '/api/user/files/{id}', 'Delete a file'],
  ['GET', '/api/user/stats', 'Totals, daily uploads, storage by type'],
  ['GET/POST', '/api/user/folders', 'List or create folders'],
  ['GET/POST', '/api/user/tags', 'List or create tags'],
  ['GET/POST', '/api/user/urls', 'List or create short links'],
  ['GET/POST', '/api/users', 'Admin: list or create users'],
  ['GET/PATCH', '/api/server/settings', 'Admin: read or update instance settings'],
  ['POST', '/api/setup', 'First-run admin account creation'],
  ['GET', '/api/healthcheck', 'Health check used by the container'],
];

const RESPONSE_SAMPLE = `{
  "files": [
    {
      "id": "f_…",
      "name": "tXAenbPS.png",
      "type": "image/png",
      "url": "http://localhost:3000/u/tXAenbPS.png"
    }
  ]
}`;

type CodeTab = 'upload' | 'link' | 'headers';

const TABS: { id: CodeTab; label: string }[] = [
  { id: 'upload', label: 'Upload' },
  { id: 'link', label: 'Short link' },
  { id: 'headers', label: 'Upload headers' },
];

export function ApiPage() {
  useTitle('API & uploaders');
  const { user } = useAuth();
  const { notify } = useToast();
  const origin = window.location.origin;
  const [token, setToken] = useState<string | null>(null);
  const [tokenError, setTokenError] = useState<string | null>(null);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [revealed, setRevealed] = useState(false);
  const [tab, setTab] = useState<CodeTab>('upload');
  const [confirmAction, setConfirmAction] = useState<'reveal' | 'rotate' | null>(null);

  const shownToken = token && revealed ? token : 'YOUR_TOKEN';

  const snippets = useMemo<Record<CodeTab, string>>(
    () => ({
      upload: `curl -X POST "${origin}/api/upload" \\
  -H "Authorization: Bearer ${shownToken}" \\
  -F "file=@./screenshot.png"`,
      link: `curl -X POST "${origin}/api/user/urls" \\
  -H "Authorization: Bearer ${shownToken}" \\
  -H "Content-Type: application/json" \\
  -d '{"destination":"https://example.com/page","vanity":"launch"}'`,
      headers: `curl -X POST "${origin}/api/upload" \\
  -H "Authorization: Bearer ${shownToken}" \\
  -H "X-Swoopd-Password: secret" \\
  -H "X-Swoopd-Deletes-At: 7d" \\
  -H "X-Swoopd-Max-Views: 25" \\
  -H "X-Swoopd-Folder: d_…" \\
  -F "file=@./report.pdf"`,
    }),
    [origin, shownToken],
  );

  const sharex = useMemo(
    () =>
      JSON.stringify(
        {
          Version: '14.0.0',
          Name: 'Swoopd',
          DestinationType: 'ImageUploader, FileUploader, TextUploader, URLShortener',
          RequestMethod: 'POST',
          RequestURL: `${origin}/api/upload`,
          Headers: { Authorization: `Bearer ${shownToken}` },
          Body: 'MultipartFormData',
          FileFormName: 'file',
          URL: '$json:files[0].url$',
        },
        null,
        2,
      ),
    [origin, shownToken],
  );

  const runReveal = async (confirmToken: string) => {
    setTokenBusy(true);
    setTokenError(null);
    try {
      const result = await getToken(confirmToken);
      setToken(result.token);
      setRevealed(true);
    } catch (caught) {
      setTokenError(caught instanceof ApiError ? caught.message : 'Could not load your API token.');
    } finally {
      setTokenBusy(false);
    }
  };

  const runRotate = async (confirmToken: string) => {
    setTokenBusy(true);
    setTokenError(null);
    try {
      const result = await rotateToken(confirmToken);
      setToken(result.token);
      setRevealed(true);
      notify('API token rotated. The old token no longer works.', 'ok');
    } catch (caught) {
      setTokenError(caught instanceof ApiError ? caught.message : 'Could not rotate the token. Try again.');
    } finally {
      setTokenBusy(false);
    }
  };

  const masked = token ? `${token.slice(0, 6)}${'•'.repeat(24)}${token.slice(-4)}` : '•'.repeat(28);

  return (
    <>
      <PageHead
        title="API & uploaders"
        sub="Every account has a personal token. Use it from scripts, ShareX, or any client that can send HTTP."
      />

      <section className="panel token-panel" aria-labelledby="token-title">
        <div className="token-head">
          <div>
            <h2 id="token-title">
              <KeyRound size={17} aria-hidden="true" /> Personal API token
            </h2>
            <p className="panel-sub">
              Send it as <span className="mono">Authorization: Bearer &lt;token&gt;</span> or{' '}
              <span className="mono">X-API-Token: &lt;token&gt;</span>. It belongs to{' '}
              <strong>{user?.username}</strong>.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() => {
              setTokenError(null);
              setConfirmAction('rotate');
            }}
            disabled={tokenBusy}
          >
            <RefreshCw size={14} aria-hidden="true" /> Rotate token
          </button>
        </div>
        <div className="token-row">
          <code className="token-value mono" data-revealed={revealed || undefined}>
            {tokenBusy ? <Spinner size={16} /> : token && revealed ? token : masked}
          </code>
          <div className="token-actions">
            {token ? (
              <>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => setRevealed((value) => !value)}
                  disabled={tokenBusy}
                  aria-pressed={revealed}
                >
                  {revealed ? <EyeOff size={14} aria-hidden="true" /> : <Eye size={14} aria-hidden="true" />}
                  {revealed ? 'Hide' : 'Show'}
                </button>
                <CopyButton text={token} label="Copy token" copiedLabel="Copied" />
              </>
            ) : (
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => {
                  setTokenError(null);
                  setConfirmAction('reveal');
                }}
                disabled={tokenBusy}
              >
                {tokenBusy ? <Spinner size={14} /> : <Eye size={14} aria-hidden="true" />}
                {tokenBusy ? 'Loading…' : 'Reveal token'}
              </button>
            )}
          </div>
        </div>
        {tokenError && (
          <p className="form-error" role="alert">
            {tokenError}
          </p>
        )}
        <p className="hint">
          Revealing the token needs your password{user?.twoFactorEnabled ? ' and authenticator code' : ''} again.
          Rotating replaces the token for every device and script that uses it. Existing shares keep working.
        </p>
      </section>

      <div className="api-grid">
        <section className="panel api-quick" aria-labelledby="quick-title">
          <header className="panel-head">
            <div>
              <h2 id="quick-title">Quick start</h2>
              <p className="panel-sub">Base URL: <span className="mono">{origin}/api</span></p>
            </div>
          </header>
          <div className="code-tabs" role="tablist" aria-label="API examples">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                role="tab"
                id={`api-tab-${item.id}`}
                aria-selected={tab === item.id}
                aria-controls="api-code-panel"
                tabIndex={tab === item.id ? 0 : -1}
                className="code-tab"
                onClick={() => setTab(item.id)}
                onKeyDown={(event) => {
                  if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
                  event.preventDefault();
                  const index = TABS.findIndex((entry) => entry.id === tab);
                  const next = TABS[(index + (event.key === 'ArrowRight' ? 1 : TABS.length - 1)) % TABS.length];
                  setTab(next.id);
                  document.getElementById(`api-tab-${next.id}`)?.focus();
                }}
              >
                {item.label}
              </button>
            ))}
          </div>
          <div className="code-block" id="api-code-panel" role="tabpanel" aria-labelledby={`api-tab-${tab}`}>
            <div className="code-block-head">
              <span className="mono">{tab === 'link' ? 'POST /api/user/urls' : 'POST /api/upload'}</span>
              <CopyButton text={snippets[tab]} label="Copy" copiedLabel="Copied" className="copy-btn-dark" />
            </div>
            <pre>
              <code>{snippets[tab]}</code>
            </pre>
          </div>
          <p className="hint">
            Upload form fields: <span className="mono">file</span> (repeatable), <span className="mono">folder</span>,{' '}
            <span className="mono">expiresIn</span> (<span className="mono">never, 1h, 1d, 7d, 30d</span>),{' '}
            <span className="mono">password</span>, <span className="mono">maxViews</span>,{' '}
            <span className="mono">format</span> (<span className="mono">random, name, date, uuid, gfycat</span>),{' '}
            <span className="mono">tagIds</span>. The response includes each public <span className="mono">url</span>.
          </p>
        </section>

        <section className="panel api-table-panel" aria-labelledby="headers-title">
          <header className="panel-head">
            <div>
              <h2 id="headers-title">Upload headers</h2>
              <p className="panel-sub">Headers work on every upload request, next to the form fields.</p>
            </div>
          </header>
          <div className="table-scroll">
            <table className="data-table">
              <thead>
                <tr>
                  <th scope="col">Header</th>
                  <th scope="col">Purpose</th>
                </tr>
              </thead>
              <tbody>
                {HEADERS.map(([name, purpose]) => (
                  <tr key={name}>
                    <td>
                      <span className="mono nowrap">{name}</span>
                    </td>
                    <td>{purpose}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <section className="panel sharex-panel" aria-labelledby="sharex-title">
        <header className="panel-head">
          <div>
            <h2 id="sharex-title">ShareX custom uploader</h2>
            <p className="panel-sub">
              Save the config as <span className="mono">swoopd.sxcu</span> and import it in ShareX. It sends
              screenshots to Swoopd and copies the returned link.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-primary"
            disabled={!token || !revealed}
            onClick={() => {
              downloadText('swoopd.sxcu', sharex, 'application/json');
              notify('Saved swoopd.sxcu.', 'ok');
            }}
          >
            <Download size={16} aria-hidden="true" /> Download .sxcu
          </button>
        </header>
        <div className="code-block">
          <div className="code-block-head">
            <span className="mono">swoopd.sxcu</span>
            <CopyButton text={sharex} label="Copy" copiedLabel="Copied" className="copy-btn-dark" />
          </div>
          <pre>
            <code>{sharex}</code>
          </pre>
        </div>
        {token && revealed && <p className="hint">The downloaded file contains your token. Keep it private.</p>}
      </section>

      <div className="api-grid">
        <section className="panel api-table-panel" aria-labelledby="endpoints-title">
          <header className="panel-head">
            <div>
              <h2 id="endpoints-title">Main endpoints</h2>
              <p className="panel-sub">Everything the dashboard uses is the same API your scripts can call.</p>
            </div>
          </header>
          <div className="table-scroll">
            <table className="data-table">
              <thead>
                <tr>
                  <th scope="col">Method</th>
                  <th scope="col">Path</th>
                  <th scope="col">Description</th>
                </tr>
              </thead>
              <tbody>
                {ENDPOINTS.map(([method, path, purpose]) => (
                  <tr key={path + method}>
                    <td>
                      <span className="badge badge-neutral mono">{method}</span>
                    </td>
                    <td>
                      <span className="mono nowrap">{path}</span>
                    </td>
                    <td>{purpose}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="hint">
            Public routes: <span className="mono">GET /u/&#123;name&#125;</span> (add{' '}
            <span className="mono">?download=1</span> to download), <span className="mono">GET /raw/&#123;name&#125;</span>{' '}
            (attachment), <span className="mono">GET /go/&#123;code&#125;</span> (redirect), plus unlock pages for
            password-protected resources.
          </p>
        </section>

        <section className="panel api-response-panel" aria-labelledby="response-title">
          <header className="panel-head">
            <div>
              <h2 id="response-title">Upload response</h2>
              <p className="panel-sub">JSON with a public link for every stored file.</p>
            </div>
            <CopyButton text={RESPONSE_SAMPLE} label="Copy" copiedLabel="Copied" className="copy-btn-dark" />
          </header>
          <div className="code-block">
            <pre>
              <code>{RESPONSE_SAMPLE}</code>
            </pre>
          </div>
          <p className="hint">
            Add the header <span className="mono">X-Swoopd-No-Json: true</span> to get plain URLs, one per line,
            instead.
          </p>
        </section>
      </div>

      <ConfirmIdentityDialog
        open={confirmAction !== null}
        onClose={() => setConfirmAction(null)}
        title={confirmAction === 'rotate' ? 'Rotate the API token?' : 'Reveal the API token?'}
        description={
          confirmAction === 'rotate'
            ? 'The current token stops working at once. Every script, ShareX config, and device that uses it must be updated with the new one. Your dashboard stays signed in.'
            : 'The token gives full access to your account. It stays visible only on this page until you leave or reload.'
        }
        confirmLabel={confirmAction === 'rotate' ? 'Rotate token' : 'Reveal token'}
        twoFactorEnabled={user?.twoFactorEnabled ?? false}
        onToken={(confirmToken) => {
          if (confirmAction === 'rotate') void runRotate(confirmToken);
          else if (confirmAction === 'reveal') void runReveal(confirmToken);
        }}
      />
    </>
  );
}
