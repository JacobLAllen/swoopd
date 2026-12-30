import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { Logo } from '../components/Logo';
import { HeroCanvas } from '../three/scenes';

interface AuthShellProps {
  title: string;
  lead: string;
  children: ReactNode;
  footer?: ReactNode;
  variant?: 'form' | 'wide';
}

/**
 * Carbon stage for sign-in, registration and setup. The swift flies on the
 * right side of the page itself: the form sits on the left, no box around
 * the scene.
 */
export function AuthShell({ title, lead, children, footer, variant = 'form' }: AuthShellProps) {
  return (
    <div className="auth-page theme-carbon">
      <div className="auth-sun" aria-hidden="true" />
      <div className="auth-word" aria-hidden="true">
        swoopd
      </div>
      <div className="auth-scene" aria-hidden="true">
        <HeroCanvas variant="auth" />
      </div>
      <header className="auth-top">
        <Logo />
        <Link to="/" className="auth-home-link">
          Back to home
        </Link>
      </header>
      <main className={`auth-main auth-main-${variant}`}>
        <section className="auth-card" aria-labelledby="auth-title">
          <h1 id="auth-title">{title}</h1>
          <p className="auth-lead">{lead}</p>
          {children}
        </section>
        {footer && <div className="auth-foot">{footer}</div>}
      </main>
      <footer className="auth-legal">
        <span>Hosted file sharing · No install needed.</span>
        <nav className="auth-legal-links" aria-label="Legal">
          <Link to="/terms">Terms</Link>
          <Link to="/privacy">Privacy</Link>
          <Link to="/contact">Contact</Link>
        </nav>
      </footer>
    </div>
  );
}
