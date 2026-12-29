import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import {
  ArrowRight,
  Download,
  Eye,
  FolderOpen,
  HardDrive,
  Link2,
  UploadCloud,
} from 'lucide-react';
import { PageHead } from './PageHead';
import { useDashboard } from './DashboardContext';
import { KindIcon } from './FileBits';
import { CopyButton } from '../../components/CopyButton';
import { ErrorBanner, LoadingBlock } from '../../components/Bits';
import { HeroCanvas } from '../../three/scenes';
import { ApiError, getStats, type UserStats } from '../../api';
import { useAuth, useTitle } from '../../lib/auth';
import {
  KIND_COLOR,
  KIND_LABEL,
  fileKind,
  formatBytes,
  formatDate,
  formatNumber,
  timeAgo,
  type FileKind,
} from '../../lib/format';

function greeting(): string {
  const hour = new Date().getHours();
  if (hour < 12) return 'Good morning';
  if (hour < 18) return 'Good afternoon';
  return 'Good evening';
}

const longDate = new Date().toLocaleDateString(undefined, {
  weekday: 'long',
  month: 'long',
  day: 'numeric',
});

export function OverviewPage() {
  useTitle('Overview');
  const { user } = useAuth();
  const { openUpload, dataVersion } = useDashboard();
  const [stats, setStats] = useState<UserStats | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);

  const load = useCallback(() => setReload((value) => value + 1), []);

  useEffect(() => {
    const controller = new AbortController();
    setError(null);
    getStats(controller.signal)
      .then((result) => setStats(result))
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load your overview.');
      });
    return () => controller.abort();
  }, [reload, dataVersion]);

  if (!user) return null;

  const username = user.username;
  const heading = `${greeting()}, ${username}.`;

  if (!stats) {
    return (
      <>
        <PageHead title={heading} sub={longDate} />
        {error ? <ErrorBanner message={error} onRetry={load} /> : <LoadingBlock label="Loading your overview…" />}
      </>
    );
  }

  const quotaText = user.quotaBytes
    ? `${Math.min(100, Math.round((stats.bytes / user.quotaBytes) * 100))}% of ${formatBytes(user.quotaBytes)} used`
    : 'Unlimited storage';

  const isEmpty = stats.files === 0 && stats.urls === 0 && stats.folders === 0;
  const maxUploads = Math.max(...stats.activity.map((point) => point.uploads), 0);
  const busiest = stats.activity.reduce(
    (best, point) => (point.uploads > best.uploads ? point : best),
    stats.activity[0] ?? { date: '', uploads: 0, bytes: 0 },
  );
  const activityTotal = stats.activity.reduce((sum, point) => sum + point.uploads, 0);
  const typeTotal = stats.byType.reduce((sum, item) => sum + item.bytes, 0);

  return (
    <>
      <PageHead
        title={heading}
        sub={
          <>
            {longDate} · {stats.urls} link{stats.urls === 1 ? '' : 's'} · {stats.folders} folder
            {stats.folders === 1 ? '' : 's'}
          </>
        }
      >
        <button type="button" className="btn btn-primary" onClick={() => openUpload()}>
          <UploadCloud size={16} aria-hidden="true" /> Upload files
        </button>
      </PageHead>

      {error && <ErrorBanner message={error} onRetry={load} />}

      {isEmpty ? (
        <section className="empty-hero" aria-labelledby="empty-title">
          <div className="empty-stage" aria-hidden="true">
            <span className="empty-sun" />
            <HeroCanvas variant="auth" />
          </div>
          <div className="empty-copy">
            <h2 id="empty-title">Nothing here yet.</h2>
            <p>
              Upload your first file. Swoopd stores it and hands you a link you can share
              right away.
            </p>
            <div className="empty-actions">
              <button type="button" className="btn btn-primary" onClick={() => openUpload()}>
                <UploadCloud size={16} aria-hidden="true" /> Upload your first file
              </button>
              <Link to="/dashboard/links" className="btn btn-ghost">
                Create a short link
              </Link>
            </div>
          </div>
        </section>
      ) : (
        <>
          <section className="stat-band" aria-label="Totals">
            <div className="stat">
              <span className="stat-label">Files</span>
              <span className="stat-value">{formatNumber(stats.files)}</span>
              <span className="stat-note">
                {stats.uploadsThisWeek} uploaded this week
              </span>
            </div>
            <div className="stat">
              <span className="stat-label">Storage</span>
              <span className="stat-value">{formatBytes(stats.bytes)}</span>
              <span className="stat-note">{quotaText}</span>
            </div>
            <div className="stat">
              <span className="stat-label">Views</span>
              <span className="stat-value">{formatNumber(stats.views)}</span>
              <span className="stat-note">
                <Eye size={12} aria-hidden="true" /> public link opens
              </span>
            </div>
            <div className="stat">
              <span className="stat-label">Downloads</span>
              <span className="stat-value">{formatNumber(stats.downloads)}</span>
              <span className="stat-note">
                <Download size={12} aria-hidden="true" /> direct downloads
              </span>
            </div>
          </section>

          <div className="overview-grid">
            <section className="panel panel-activity" aria-labelledby="activity-title">
              <header className="panel-head">
                <div>
                  <h2 id="activity-title">Uploads, last 30 days</h2>
                  <p className="panel-sub">
                    {activityTotal} upload{activityTotal === 1 ? '' : 's'}
                    {maxUploads > 0 ? ` · busiest day: ${busiest.uploads} on ${formatDate(busiest.date)}` : ''}
                  </p>
                </div>
              </header>
              {maxUploads === 0 ? (
                <p className="panel-empty">No uploads in the last 30 days. New uploads show up here.</p>
              ) : (
                <div
                  className="act-chart"
                  role="img"
                  aria-label={`Bar chart of uploads per day over the last 30 days. ${activityTotal} uploads in total. Busiest day: ${busiest.uploads} uploads on ${formatDate(busiest.date)}.`}
                >
                  <div className="act-bars">
                    {stats.activity.map((point) => {
                      const height = maxUploads > 0 ? (point.uploads / maxUploads) * 100 : 0;
                      return (
                        <span
                          key={point.date}
                          className={`act-bar ${point.uploads > 0 ? 'has-uploads' : ''}`.trim()}
                          style={{ height: `${Math.max(point.uploads > 0 ? 6 : 1.5, height)}%` }}
                          title={`${formatDate(point.date)}: ${point.uploads} upload${point.uploads === 1 ? '' : 's'} · ${formatBytes(point.bytes)}`}
                        />
                      );
                    })}
                  </div>
                  <div className="act-axis" aria-hidden="true">
                    <span>{formatDate(stats.activity[0]?.date)}</span>
                    <span>Today</span>
                  </div>
                </div>
              )}
            </section>

            <section className="panel panel-types" aria-labelledby="types-title">
              <header className="panel-head">
                <div>
                  <h2 id="types-title">Storage by type</h2>
                  <p className="panel-sub">{formatBytes(stats.bytes)} across {stats.byType.length} kind{stats.byType.length === 1 ? '' : 's'}</p>
                </div>
              </header>
              {typeTotal > 0 && (
                <div className="type-bar" aria-hidden="true">
                  {stats.byType.map((item) => (
                    <span
                      key={item.kind}
                      style={{
                        width: `${(item.bytes / typeTotal) * 100}%`,
                        background: KIND_COLOR[item.kind as FileKind] ?? KIND_COLOR.other,
                      }}
                    />
                  ))}
                </div>
              )}
              <ul className="type-list">
                {stats.byType.map((item) => {
                  const kind = item.kind as FileKind;
                  const share = typeTotal > 0 ? Math.round((item.bytes / typeTotal) * 100) : 0;
                  return (
                    <li key={item.kind}>
                      <span className="tag-dot" style={{ background: KIND_COLOR[kind] ?? KIND_COLOR.other }} aria-hidden="true" />
                      <span className="type-name">{KIND_LABEL[kind] ?? item.kind}</span>
                      <span className="type-count">{item.count} file{item.count === 1 ? '' : 's'}</span>
                      <span className="type-bytes">{formatBytes(item.bytes)}</span>
                      <span className="type-share">{share}%</span>
                    </li>
                  );
                })}
              </ul>
              <div className="type-meta">
                <Link to="/dashboard/folders" className="text-link">
                  <FolderOpen size={14} aria-hidden="true" /> {stats.folders} folder{stats.folders === 1 ? '' : 's'}
                </Link>
                <Link to="/dashboard/links" className="text-link">
                  <Link2 size={14} aria-hidden="true" /> {stats.urls} short link{stats.urls === 1 ? '' : 's'}
                </Link>
                <span className="type-meta-item">
                  <HardDrive size={14} aria-hidden="true" /> {formatBytes(stats.bytes)}
                </span>
              </div>
            </section>
          </div>

          <section className="panel panel-recent" aria-labelledby="recent-title">
            <header className="panel-head">
              <div>
                <h2 id="recent-title">Recent files</h2>
                <p className="panel-sub">Your latest uploads and their share links.</p>
              </div>
              <Link to="/dashboard/files" className="text-link">
                All files <ArrowRight size={14} aria-hidden="true" />
              </Link>
            </header>
            {stats.recentFiles.length === 0 ? (
              <p className="panel-empty">No files yet. Upload one to see it here.</p>
            ) : (
              <ul className="recent-list">
                {stats.recentFiles.map((file) => {
                  const kind = fileKind(file.mime);
                  return (
                    <li key={file.id}>
                      <span className={`recent-icon kind-${kind}`} aria-hidden="true">
                        <KindIcon kind={kind} size={18} />
                      </span>
                      <span className="recent-text">
                        <strong>{file.originalName}</strong>
                        <span>
                          {formatBytes(file.size)} · {timeAgo(file.createdAt)}
                        </span>
                      </span>
                      <CopyButton text={file.url} label="Copy link" copiedLabel="Copied" className="recent-copy" />
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        </>
      )}
    </>
  );
}
