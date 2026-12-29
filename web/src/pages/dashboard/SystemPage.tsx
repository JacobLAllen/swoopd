import { useCallback, useEffect, useState } from 'react';
import { Activity, Database, HardDrive, RefreshCw, Server } from 'lucide-react';
import { PageHead } from './PageHead';
import { BackupPanel } from './BackupPanel';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import {
  ApiError,
  getSystemInfo,
  listEvents,
  type ServerEvent,
  type SystemInfo,
} from '../../api';
import { useTitle } from '../../lib/auth';
import { formatBytes, formatDateTime, formatNumber, timeAgo } from '../../lib/format';

const ACTION_LABEL: Record<string, string> = {
  setup: 'Setup',
  login: 'Sign in',
  register: 'New account',
  upload: 'Upload',
  delete: 'Delete',
  folder: 'Folder',
  tag: 'Tags',
  backup: 'Backup',
  restore: 'Restore',
  user: 'User',
  domain: 'Domain',
  security: 'Security',
  invite: 'Invite',
};

const ACTION_BADGE: Record<string, string> = {
  setup: 'badge-ok',
  login: 'badge-neutral',
  upload: 'badge-ember',
  delete: 'badge-danger',
  restore: 'badge-warn',
  backup: 'badge-ember',
  domain: 'badge-ember',
  user: 'badge-neutral',
  security: 'badge-ok',
  invite: 'badge-ok',
};

function formatUptime(totalSeconds: number): string {
  const days = Math.floor(totalSeconds / 86400);
  const hours = Math.floor((totalSeconds % 86400) / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${minutes}m`;
  if (minutes > 0) return `${minutes}m`;
  return `${totalSeconds}s`;
}

export function SystemPage() {
  useTitle('System');
  const [info, setInfo] = useState<SystemInfo | null>(null);
  const [infoError, setInfoError] = useState<string | null>(null);
  const [events, setEvents] = useState<ServerEvent[] | null>(null);
  const [eventsError, setEventsError] = useState<string | null>(null);
  const [eventsBusy, setEventsBusy] = useState(false);
  const [reload, setReload] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setInfoError(null);
    getSystemInfo(controller.signal)
      .then(setInfo)
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setInfoError(caught instanceof ApiError ? caught.message : 'Could not load server status.');
      });
    return () => controller.abort();
  }, [reload]);

  useEffect(() => {
    const controller = new AbortController();
    setEventsError(null);
    setEventsBusy(true);
    listEvents(60, controller.signal)
      .then((list) => {
        setEvents(list);
        setEventsBusy(false);
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setEventsError(caught instanceof ApiError ? caught.message : 'Could not load the activity log.');
        setEventsBusy(false);
      });
    return () => controller.abort();
  }, [reload]);

  const refreshEvents = useCallback(() => setReload((value) => value + 1), []);

  const storageTotal = info ? info.dbBytes + info.uploadsBytes + info.thumbsBytes : 0;

  return (
    <>
      <PageHead
        title="System"
        sub="Server status, storage, backups, and the latest activity on this instance."
      >
        <button type="button" className="btn btn-ghost" onClick={() => setReload((value) => value + 1)}>
          <RefreshCw size={15} aria-hidden="true" /> Refresh
        </button>
      </PageHead>

      <div className="system-grid">
        {infoError && !info && <ErrorBanner message={infoError} onRetry={() => setReload((value) => value + 1)} />}
        {!info && !infoError && <LoadingBlock label="Loading server status…" />}

        {info && (
          <>
            <section className="panel settings-panel" aria-labelledby="sys-server-title">
              <header className="panel-head">
                <div>
                  <h2 id="sys-server-title">
                    <Server size={17} aria-hidden="true" /> Server
                  </h2>
                  <p className="panel-sub">How this instance runs right now.</p>
                </div>
                <span className={`badge ${info.frontendBuilt ? 'badge-ok' : 'badge-warn'}`}>
                  {info.frontendBuilt ? 'Frontend built' : 'Frontend missing'}
                </span>
              </header>
              <dl className="facts">
                <div>
                  <dt>Version</dt>
                  <dd className="mono">v{info.version}</dd>
                </div>
                <div>
                  <dt>Uptime</dt>
                  <dd>{formatUptime(info.uptimeSeconds)}</dd>
                </div>
                <div>
                  <dt>Instance</dt>
                  <dd>{info.instanceName}</dd>
                </div>
                <div>
                  <dt>Registration</dt>
                  <dd>
                    {info.registrationEnabled ? 'Open' : info.inviteRegistrationEnabled ? 'Invite only' : 'Closed'}
                  </dd>
                </div>
                <div>
                  <dt>Max upload</dt>
                  <dd>{info.maxUploadMb} MB per file</dd>
                </div>
                <div>
                  <dt>File names</dt>
                  <dd>{info.filesLength} characters</dd>
                </div>
                <div>
                  <dt>Cleanup</dt>
                  <dd>every {info.cleanupIntervalSecs} s</dd>
                </div>
                <div>
                  <dt>Public URL</dt>
                  <dd className="mono">{info.publicUrl ?? 'From request host'}</dd>
                </div>
              </dl>
              <p className="hint system-path">
                Data folder: <span className="mono">{info.dataDir}</span>
              </p>
            </section>

            <section className="panel settings-panel" aria-labelledby="sys-storage-title">
              <header className="panel-head">
                <div>
                  <h2 id="sys-storage-title">
                    <HardDrive size={17} aria-hidden="true" /> Storage
                  </h2>
                  <p className="panel-sub">Disk use and record counts.</p>
                </div>
                <span className="badge badge-neutral">
                  <Database size={12} aria-hidden="true" /> {formatBytes(storageTotal)}
                </span>
              </header>
              <dl className="facts">
                <div>
                  <dt>Database</dt>
                  <dd>{formatBytes(info.dbBytes)}</dd>
                </div>
                <div>
                  <dt>Uploads</dt>
                  <dd>{formatBytes(info.uploadsBytes)}</dd>
                </div>
                <div>
                  <dt>Thumbnails</dt>
                  <dd>{formatBytes(info.thumbsBytes)}</dd>
                </div>
                <div>
                  <dt>Files</dt>
                  <dd>{formatNumber(info.filesCount)}</dd>
                </div>
                <div>
                  <dt>Accounts</dt>
                  <dd>{formatNumber(info.usersCount)}</dd>
                </div>
                <div>
                  <dt>Short links</dt>
                  <dd>{formatNumber(info.urlsCount)}</dd>
                </div>
                <div>
                  <dt>Folders</dt>
                  <dd>{formatNumber(info.foldersCount)}</dd>
                </div>
                <div>
                  <dt>Bio pages</dt>
                  <dd>
                    {formatNumber(info.bioPagesCount)}
                    {info.bioDomainsCount > 0 &&
                      ` · ${formatNumber(info.bioDomainsCount)} domain${info.bioDomainsCount === 1 ? '' : 's'}`}
                  </dd>
                </div>
              </dl>
            </section>
          </>
        )}
      </div>

      <div className="system-stack">
        <BackupPanel />

        <section className="panel settings-panel" aria-labelledby="sys-events-title">
          <header className="panel-head">
            <div>
              <h2 id="sys-events-title">
                <Activity size={17} aria-hidden="true" /> Activity
              </h2>
              <p className="panel-sub">
                The newest {events?.length ?? 0} events on this server, up to 500 are kept.
              </p>
            </div>
            <button type="button" className="btn btn-ghost btn-sm" onClick={refreshEvents} disabled={eventsBusy}>
              {eventsBusy ? <Spinner size={14} /> : <RefreshCw size={14} aria-hidden="true" />} Refresh
            </button>
          </header>

          {eventsError && !events && <ErrorBanner message={eventsError} onRetry={refreshEvents} />}
          {!events && !eventsError && <LoadingBlock label="Loading activity…" />}
          {events && events.length === 0 && <p className="panel-empty">No activity recorded yet.</p>}
          {events && events.length > 0 && (
            <ol className="event-list">
              {events.map((event) => (
                <li key={event.id} className="event-row">
                  <time className="event-time" dateTime={event.createdAt} title={formatDateTime(event.createdAt)}>
                    {timeAgo(event.createdAt)}
                  </time>
                  <span className={`badge ${ACTION_BADGE[event.action] ?? 'badge-neutral'}`}>
                    {ACTION_LABEL[event.action] ?? event.action}
                  </span>
                  <span className="event-text">
                    <strong>{event.username ?? 'System'}</strong>
                    <span>{event.summary}</span>
                  </span>
                </li>
              ))}
            </ol>
          )}
        </section>
      </div>
    </>
  );
}
