import { Link } from 'react-router-dom';

export function LogoMark({ size = 28 }: { size?: number }) {
  return (
    <span className="logo-mark" style={{ width: size, height: size }} aria-hidden="true">
      <svg viewBox="0 0 24 24" width={Math.round(size * 0.62)} height={Math.round(size * 0.62)}>
        <path d="M13.5 2 4 13.2h6.1L9.8 22 20 10.4h-6.4L13.5 2Z" fill="currentColor" />
      </svg>
    </span>
  );
}

interface LogoProps {
  to?: string;
  className?: string;
  label?: string;
}

export function Logo({ to = '/', className = '', label = 'Swoopd home' }: LogoProps) {
  return (
    <Link to={to} className={`logo ${className}`.trim()} aria-label={label}>
      <LogoMark />
      <span className="logo-word">swoopd</span>
    </Link>
  );
}
