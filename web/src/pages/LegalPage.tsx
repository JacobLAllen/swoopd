import { Fragment, useEffect, useState } from 'react';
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
  const blocks = text
    .split(/\n{2,}/)
    .map((block) => block.trim())
    .filter(Boolean);
  return (
    <>
      {blocks.map((block, index) => {
        const lines = block
          .split('\n')
          .map((line) => line.trim())
          .filter(Boolean);
        if (lines.length > 1 && lines.every((line) => line.startsWith('- '))) {
          return (
            <ul key={index}>
              {lines.map((line, item) => (
                <li key={item}>{line.slice(2)}</li>
              ))}
            </ul>
          );
        }
        const heading = lines.length === 1 && /^\d+\.\s/.test(lines[0]);
        if (heading) {
          return <h2 key={index}>{lines[0]}</h2>;
        }
        return (
          <p key={index}>
            {lines.map((line, item) => (
              <Fragment key={item}>
                {item > 0 && <br />}
                {line}
              </Fragment>
            ))}
          </p>
        );
      })}
    </>
  );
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
