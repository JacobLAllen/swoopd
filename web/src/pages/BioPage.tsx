import { useEffect, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { ArrowLeft, RefreshCw } from 'lucide-react';
import { ApiError, getPublicBio, type BioPublic } from '../api';
import { BioView } from './bio/BioView';
import { LogoMark } from '../components/Logo';
import { Spinner } from '../components/Bits';
import { useTitle } from '../lib/auth';

/** Full-screen stage for a public bio page. */
export function BioPage({ data }: { data: BioPublic }) {
  useTitle(data.displayName || `@${data.slug}`);
  return (
    <div className="bio-page theme-carbon">
      <BioView data={data} />
    </div>
  );
}

function BioNotice({
  kind,
  onRetry,
}: {
  kind: 'loading' | 'missing' | 'error';
  onRetry?: () => void;
}) {
  return (
    <div className="bio-page bio-page-notice theme-carbon">
      <div className="bio-notice">
        <span className="bio-notice-mark" aria-hidden="true">
          <LogoMark size={34} />
        </span>
        {kind === 'loading' && (
          <>
            <Spinner size={22} />
            <p role="status">Loading bio page…</p>
          </>
        )}
        {kind === 'missing' && (
          <>
            <h1>This bio page is not here.</h1>
            <p>The address may be wrong, or the owner moved to a new one.</p>
            <Link to="/" className="btn btn-ghost-light btn-sm">
              <ArrowLeft size={15} aria-hidden="true" /> Go to Swoopd
            </Link>
          </>
        )}
        {kind === 'error' && (
          <>
            <h1>Could not load this page.</h1>
            <p>The server did not answer. Check your connection and try again.</p>
            {onRetry && (
              <button type="button" className="btn btn-primary btn-sm" onClick={onRetry}>
                <RefreshCw size={15} aria-hidden="true" /> Try again
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

/** Route for /bio/:slug. */
export function BioSlugRoute() {
  useTitle('Bio page');
  const { slug = '' } = useParams();
  const [data, setData] = useState<BioPublic | null>(null);
  const [status, setStatus] = useState<'loading' | 'ready' | 'missing' | 'error'>('loading');
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setStatus('loading');
    setData(null);
    getPublicBio(slug, controller.signal)
      .then((result) => {
        setData(result);
        setStatus('ready');
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setStatus(caught instanceof ApiError && caught.status === 404 ? 'missing' : 'error');
      });
    return () => controller.abort();
  }, [slug, attempt]);

  if (status === 'ready' && data) return <BioPage data={data} />;
  if (status === 'loading') return <BioNotice kind="loading" />;
  if (status === 'missing') return <BioNotice kind="missing" />;
  return <BioNotice kind="error" onRetry={() => setAttempt((value) => value + 1)} />;
}
