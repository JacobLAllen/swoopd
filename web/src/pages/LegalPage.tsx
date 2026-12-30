import { Fragment, useEffect, useState, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { ArrowLeft, Mail, ShieldCheck } from 'lucide-react';
import { Logo } from '../components/Logo';
import { Spinner } from '../components/Bits';
import { ApiError, getLegal, type LegalInfo } from '../api';
import { useAuth, useTitle } from '../lib/auth';
import { formatDate } from '../lib/format';

export type LegalKind = 'terms' | 'privacy' | 'contact';

const TITLES: Record<LegalKind, string> = {
  terms: 'Terms of Service',
  privacy: 'Privacy Policy',
  contact: 'Contact and abuse',
};

function LegalText({ text }: { text: string }) {
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const nodes: ReactNode[] = [];
  let key = 0;
  let index = 0;

  while (index < lines.length) {
    const line = lines[index].trim();
    if (!line) {
      index += 1;
      continue;
    }
    if (/^\d+\.\s+/.test(line)) {
      nodes.push(<h2 key={key++}>{line}</h2>);
      index += 1;
      continue;
    }
    if (line.startsWith('- ')) {
      const items: string[] = [];
      while (index < lines.length) {
        const item = lines[index].trim();
        if (!item) {
          index += 1;
          continue;
        }
        if (!item.startsWith('- ')) break;
        if (item.length > 2) items.push(item.slice(2).trim());
        index += 1;
      }
      if (items.length > 0) {
        nodes.push(
          <ul key={key++}>
            {items.map((item, itemIndex) => (
              <li key={itemIndex}>{item}</li>
            ))}
          </ul>,
        );
      }
      continue;
    }
    const paragraph: string[] = [];
    while (index < lines.length) {
      const next = lines[index].trim();
      if (!next || /^\d+\.\s+/.test(next) || next.startsWith('- ')) break;
      paragraph.push(next);
      index += 1;
    }
    nodes.push(
      <p key={key++}>
        {paragraph.map((entry, entryIndex) => (
          <Fragment key={entryIndex}>
            {entryIndex > 0 && <br />}
            {entry}
          </Fragment>
        ))}
      </p>,
    );
  }

  return <>{nodes}</>;
}

/** Public Terms, Privacy, and Contact pages, filled from the server settings. */
export function LegalPage({ kind }: { kind: LegalKind }) {
  useTitle(TITLES[kind]);
  const { user } = useAuth();
  const [legal, setLegal] = useState<LegalInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setLegal(null);
    setError(null);
    getLegal()
      .then((result) => {
        if (alive) setLegal(result);
      })
      .catch((caught) => {
        if (!alive) return;
        setError(caught instanceof ApiError ? caught.message : 'Could not load this page. Try again.');
      });
    return () => {
      alive = false;
    };
  }, [kind]);

  const text = legal ? (kind === 'terms' ? legal.termsText : legal.privacyText) : '';

  return (
    <div className="legal-page theme-carbon">
      <header className="legal-top">
        <Logo />
        <nav className="legal-top-nav" aria-label="Account">
          <Link to={user ? '/dashboard' : '/login'}>{user ? 'Dashboard' : 'Sign in'}</Link>
        </nav>
      </header>

      <main className="legal-main">
        {error ? (
          <div className="legal-error">
            <h1>This page could not load.</h1>
            <p>{error}</p>
            <button type="button" className="btn btn-primary" onClick={() => window.location.reload()}>
              Try again
            </button>
          </div>
        ) : !legal ? (
          <div className="legal-loading">
            <Spinner size={22} />
            <span className="sr-only">Loading</span>
          </div>
        ) : (
          <article className="legal-article">
            <p className="legal-eyebrow">{legal.instanceName}</p>
            <h1>{TITLES[kind]}</h1>
            <p className="legal-meta">
              {kind === 'contact'
                ? `Run by ${legal.operatorName}. Report abuse, ask a privacy question, or get help with your account.`
                : `Operated by ${legal.operatorName}${legal.updatedAt ? ` · Updated ${formatDate(legal.updatedAt)}` : ''}`}
            </p>

            {kind === 'contact' ? (
              <>
                <section className="legal-contact-card">
                  <span className="legal-contact-icon" aria-hidden="true">
                    <ShieldCheck size={22} />
                  </span>
                  <div>
                    <h2>Reach the operator</h2>
                    {legal.contactEmail ? (
                      <>
                        <p>
                          Email <strong>{legal.operatorName}</strong> for support, abuse reports, or privacy requests.
                        </p>
                        <a className="btn btn-primary" href={`mailto:${legal.contactEmail}`}>
                          <Mail size={16} aria-hidden="true" /> {legal.contactEmail}
                        </a>
                      </>
                    ) : (
                      <p>
                        This server has not published a contact address yet. Ask the administrator of{' '}
                        {legal.instanceName} directly, or use the account tools in Settings if you can sign in.
                      </p>
                    )}
                  </div>
                </section>
                <h2>Report abuse</h2>
                <p>
                  Include the full link to the file, bio page, or short link, what is wrong with it, and how to reach
                  you. Reports about illegal content, malware, or leaked personal data are handled first.
                </p>
                <h2>Privacy requests</h2>
                <p>
                  You can change or remove your email, download a copy of your data, and delete your account yourself
                  under Settings. For other requests, contact the operator{legal.contactEmail ? ` at ${legal.contactEmail}` : ''}.
                </p>
                <h2>Security</h2>
                <p>
                  Found a security problem? Send the details to the operator instead of posting them publicly. Include
                  the steps to reproduce it if you can.
                </p>
              </>
            ) : (
              <div className="legal-body">
                <LegalText text={text} />
              </div>
            )}

            <div className="legal-next">
              <Link to="/" className="legal-back">
                <ArrowLeft size={15} aria-hidden="true" /> Back to {legal.instanceName}
              </Link>
            </div>
          </article>
        )}
      </main>

      <footer className="legal-foot">
        <span>
          © {new Date().getFullYear()} {legal?.operatorName ?? 'Swoopd'}
        </span>
        <nav aria-label="Legal">
          <Link to="/terms">Terms</Link>
          <Link to="/privacy">Privacy</Link>
          <Link to="/contact">Contact</Link>
        </nav>
      </footer>
    </div>
  );
}
