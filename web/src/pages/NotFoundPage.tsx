import { Link } from 'react-router-dom';
import { ArrowLeft, LayoutDashboard } from 'lucide-react';
import { Logo } from '../components/Logo';
import { HeroCanvas } from '../three/scenes';
import { useAuth, useTitle } from '../lib/auth';

export function NotFoundPage() {
  useTitle('Page not found');
  const { user } = useAuth();
  return (
    <div className="lost-page theme-carbon">
      <div className="lost-sun" aria-hidden="true" />
      <div className="lost-scene" aria-hidden="true">
        <HeroCanvas variant="lost" />
      </div>
      <header className="lost-top">
        <Logo />
      </header>
      <main className="lost-main">
        <p className="lost-code" aria-hidden="true">
          404
        </p>
        <h1>This page flew off.</h1>
        <p className="lost-lead">
          The link may be old, or the page may have moved. Your files and links are still where you left
          them.
        </p>
        <div className="lost-actions">
          <Link to="/" className="btn btn-primary">
            <ArrowLeft size={16} aria-hidden="true" /> Back to home
          </Link>
          {user && (
            <Link to="/dashboard" className="btn btn-ghost-light">
              <LayoutDashboard size={16} aria-hidden="true" /> Open dashboard
            </Link>
          )}
        </div>
      </main>
    </div>
  );
}
