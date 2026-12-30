import { useEffect, useMemo, useRef, useState, type ComponentType } from 'react';
import { Link } from 'react-router-dom';
import {
  ArrowDown,
  ArrowRight,
  ArrowUpRight,
  Check,
  Lock,
  Menu,
  Rocket,
  ShieldCheck,
  Terminal,
  TimerReset,
  X,
} from 'lucide-react';
import { Logo, LogoMark } from '../components/Logo';
import { CopyButton } from '../components/CopyButton';
import { HeroCanvas, JourneyCanvas } from '../three/scenes';
import { LockDemo, OrganizeDemo, ShareDemo } from './landing/Demos';
import { KindIcon } from './dashboard/FileBits';
import { BioIcon } from './bio/BioView';
import { useAuth, useTitle } from '../lib/auth';
import { usePrefersReducedMotion, useReveal } from '../lib/motion';
import { clamp01, range, smooth } from '../three/parts';

const NAV = [
  { href: '#features', label: 'Features' },
  { href: '#bio', label: 'Bio pages' },
  { href: '#journey', label: 'The flight' },
  { href: '#developers', label: 'Developers' },
  { href: '#why', label: 'Why Swoopd' },
];

type FeatureTab = 'share' | 'organize' | 'lock';

const FEATURE_TABS: { id: FeatureTab; label: string }[] = [
  { id: 'share', label: 'Share' },
  { id: 'organize', label: 'Organize' },
  { id: 'lock', label: 'Lock' },
];

const FEATURE_COPY: Record<FeatureTab, { heading: string; body: string; points: string[] }> = {
  share: {
    heading: 'A link you can hand to anyone.',
    body: 'Upload from the dashboard and Swoopd returns a clean /u/ link. Raw downloads use ?download=1. Short links live under /go/ with their own codes, click counts, and limits.',
    points: [
      'Up to 20 files in one upload',
      'Password, expiry, and view limit on any file',
      'Short links with custom codes, click limits, and pause',
      'ShareX .sxcu config and upload headers for scripts',
    ],
  },
  organize: {
    heading: 'Find it again in one search.',
    body: 'Color-coded folders and tags keep every file in its place. Filter by type, folder, or tag, sort by name, size, or views, and switch between grid and list.',
    points: [
      'Folders with a color that scans at a glance',
      'Tags across folders, each with a file count',
      'Search by original name or stored name',
      'Grid and list views for every screen size',
    ],
  },
  lock: {
    heading: 'Locked down by default.',
    body: 'Passwords are hashed with Argon2. Expired files and links are removed on a timer, and wrong passwords are rate limited per client address.',
    points: [
      'Clean unlock pages for password-protected files',
      'Set a password, a view limit, or a click limit',
      'Expired files and links are removed automatically',
      'Repeated wrong passwords are paused for a minute',
    ],
  },
};

const FEATURE_DEMOS: Record<FeatureTab, ComponentType> = {
  share: ShareDemo,
  organize: OrganizeDemo,
  lock: LockDemo,
};

const BEATS = [
  {
    id: 'drop',
    title: 'Drop',
    text: 'Drag in a file, or send twenty at once. Uploads stream straight to your storage, with a thumbnail for images.',
    from: 0.015,
    to: 0.235,
    still: 0.13,
  },
  {
    id: 'seal',
    title: 'Seal',
    text: 'Add a password, an expiry date, or a view limit. Visitors unlock the file on a clean page.',
    from: 0.265,
    to: 0.465,
    still: 0.31,
  },
  {
    id: 'shelter',
    title: 'Shelter',
    text: 'Files, folders, tags, and short links stay together in your account.',
    from: 0.5,
    to: 0.705,
    still: 0.6,
  },
  {
    id: 'share',
    title: 'Share',
    text: 'Copy a /u/ link or a /go/ short link. Set a click limit, pause it later, or let it expire on its own.',
    from: 0.735,
    to: 0.955,
    still: 0.86,
  },
];

const FIRST_STEP_SIGNUP = {
  title: 'Create your account',
  body: 'Pick a username and a password. You land in your dashboard right away, with nothing to install.',
};

const FIRST_STEP_SIGNIN = {
  title: 'Sign in to your account',
  body: 'Use your username and password to open your dashboard, with nothing to install.',
};

const STEPS = [
  {
    title: 'Upload and organize',
    body: 'Drag files in from any device. Group them in folders and tags, or add a password, an expiry date, and a view limit.',
  },
  {
    title: 'Share your link',
    body: 'Copy the clean /u/ link or make a short /go/ link. You can also publish a bio page for all your links.',
  },
];

const SAMPLE_ACTIVITY = [
  1, 0, 3, 2, 0, 0, 4, 1, 2, 0, 1, 3, 2, 1, 0, 0, 5, 2, 1, 0, 2, 2, 0, 3, 1, 0, 4, 2, 1, 2,
];

const SAMPLE_TYPES = [
  { kind: 'image', label: 'Images', count: 142, bytes: 1960, share: 58, color: '#ff6a35' },
  { kind: 'document', label: 'Documents', count: 74, bytes: 740, share: 22, color: '#d8d0bf' },
  { kind: 'video', label: 'Video', count: 12, bytes: 470, share: 14, color: '#e3a53d' },
  { kind: 'archive', label: 'Archives', count: 20, bytes: 200, share: 6, color: '#8c9099' },
];

const SAMPLE_RECENT = [
  { name: 'launch-cover.png', meta: '1.2 MB · 2 h ago', kind: 'image' as const },
  { name: 'release-notes.md', meta: '4 KB · 5 h ago', kind: 'document' as const },
  { name: 'northwind-hero.png', meta: '912 KB · 2 d ago', kind: 'image' as const },
];

type DevTab = 'upload' | 'link' | 'sharex';

const DEV_TABS: { id: DevTab; label: string }[] = [
  { id: 'upload', label: 'Upload' },
  { id: 'link', label: 'Short link' },
  { id: 'sharex', label: 'ShareX' },
];

function useMediaQuery(query: string): boolean {
  const [matches, setMatches] = useState(() =>
    typeof window !== 'undefined' ? window.matchMedia(query).matches : false,
  );
  useEffect(() => {
    const media = window.matchMedia(query);
    const onChange = () => setMatches(media.matches);
    onChange();
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, [query]);
  return matches;
}

function Heading({
  label,
  title,
  lead,
  id,
}: {
  label: string;
  title: string;
  lead?: string;
  id: string;
}) {
  return (
    <div className="section-head" data-reveal>
      <p className="section-label">{label}</p>
      <h2 id={id}>{title}</h2>
      {lead && <p className="section-lead">{lead}</p>}
    </div>
  );
}

/**
 * The scroll film. It owns its scroll progress, so scrolling re-renders only
 * this section (captions, dots, rail, canvas) and not the rest of the page.
 */
function JourneySection({ pinned, reduced }: { pinned: boolean; reduced: boolean }) {
  const ref = useRef<HTMLElement>(null);
  const [progress, setProgress] = useState(0);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    if (!pinned) return;
    const element = ref.current;
    if (!element) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const rect = element.getBoundingClientRect();
      const total = rect.height - window.innerHeight;
      setProgress(total > 0 ? clamp01(-rect.top / total) : 0);
      setVisible(rect.bottom > -80 && rect.top < window.innerHeight + 80);
    };
    const onScroll = () => {
      if (!frame) frame = window.requestAnimationFrame(measure);
    };
    measure();
    window.addEventListener('scroll', onScroll, { passive: true });
    window.addEventListener('resize', onScroll);
    return () => {
      window.removeEventListener('scroll', onScroll);
      window.removeEventListener('resize', onScroll);
      if (frame) window.cancelAnimationFrame(frame);
    };
  }, [pinned]);

  const captions = useMemo(
    () =>
      BEATS.map((beat) => {
        const fade = 0.03;
        const opacity =
          smooth(range(progress, beat.from, beat.from + fade)) *
          (1 - smooth(range(progress, beat.to - fade, beat.to)));
        return { ...beat, opacity };
      }),
    [progress],
  );

  if (!pinned) {
    return (
      <section id="journey" className="journey is-stacked" aria-labelledby="journey-title">
        <div className="wrap">
          <div className="journey-head journey-head-static">
            <p className="section-label">The flight of a file</p>
            <h2 id="journey-title">Four beats, from upload to link.</h2>
            <p className="journey-hint">
              {reduced
                ? 'Still frames for each beat, because reduced motion is on.'
                : 'Each beat shown as a still frame.'}
            </p>
          </div>
          <ol className="journey-steps">
            {BEATS.map((beat) => (
              <li key={beat.id} className="journey-step">
                <div className="journey-still" aria-hidden="true">
                  <span className="journey-sun" />
                  <JourneyCanvas progress={beat.still} active={false} />
                </div>
                <div className="journey-step-text">
                  <h3>{beat.title}</h3>
                  <p>{beat.text}</p>
                </div>
              </li>
            ))}
          </ol>
        </div>
      </section>
    );
  }

  return (
    <section
      ref={ref}
      id="journey"
      className="journey is-pinned"
      aria-labelledby="journey-title"
      style={{ height: '440svh' }}
    >
      <div className="journey-stage">
        <span className="journey-sun" aria-hidden="true" />
        <span className="journey-floor" aria-hidden="true" />
        <div className="journey-canvas" aria-hidden="true">
          <JourneyCanvas progress={progress} active={visible && pinned} />
        </div>
        <div className="journey-head">
          <p className="section-label">The flight of a file</p>
          <h2 id="journey-title">Four beats, from upload to link.</h2>
          <p className="journey-hint">Scroll to move the file along.</p>
        </div>
        <div className="journey-captions">
          {captions.map((beat) => (
            <article
              key={beat.id}
              className="journey-caption"
              style={{
                opacity: beat.opacity,
                transform: `translateY(${(1 - beat.opacity) * 18}px)`,
                visibility: beat.opacity < 0.02 ? 'hidden' : 'visible',
              }}
              aria-hidden={beat.opacity < 0.05 ? true : undefined}
            >
              <h3>{beat.title}</h3>
              <p>{beat.text}</p>
            </article>
          ))}
        </div>
        <div className="journey-dots" aria-hidden="true">
          {BEATS.map((beat) => (
            <span key={beat.id} data-on={progress >= beat.from && progress <= beat.to ? 'true' : undefined} />
          ))}
        </div>
        <div className="journey-rail" aria-hidden="true">
          <span style={{ transform: `scaleX(${progress})` }} />
        </div>
      </div>
    </section>
  );
}

export function LandingPage() {
  useTitle('Hosted file sharing');
  const { setup, user } = useAuth();
  const reduced = usePrefersReducedMotion();
  useReveal();

  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://localhost:3000';
  const initialized = !!setup?.initialized;
  const signupOpen =
    initialized && !!(setup?.registrationEnabled || setup?.inviteRegistrationEnabled);
  const version = setup?.version ?? '1.0.0';

  /* Header state. */
  const [scrolled, setScrolled] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 24);
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);
  useEffect(() => {
    if (!menuOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setMenuOpen(false);
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [menuOpen]);

  const primaryCta = user
    ? { to: '/dashboard', label: 'Open dashboard' }
    : !initialized
      ? { to: '/setup', label: 'Set up your server' }
      : signupOpen
        ? { to: '/register', label: 'Create your account' }
        : { to: '/login', label: 'Sign in' };
  const heroLead =
    signupOpen || !initialized
      ? 'Swoopd is hosted file sharing. Create your account, upload a file, and get a clean link to share. No install, no server to run, no maintenance.'
      : user
        ? 'Swoopd is hosted file sharing. Upload a file and get a clean link to share. No install, no server to run, no maintenance.'
        : 'Swoopd is hosted file sharing. Sign in, upload a file, and get a clean link to share. No install, no server to run, no maintenance.';
  const steps = [signupOpen || !initialized ? FIRST_STEP_SIGNUP : FIRST_STEP_SIGNIN, ...STEPS];
  const howLead =
    signupOpen || !initialized
      ? 'No downloads, no setup, and no server to manage. Create an account and share your first file in a minute.'
      : user
        ? 'No downloads, no setup, and no server to manage. Upload a file and share your first link in a minute.'
        : 'No downloads, no setup, and no server to manage. Sign in and share your first file in a minute.';
  const ctaLead =
    signupOpen || !initialized
      ? 'Create your account, upload a file, and send a link. No install and no setup.'
      : user
        ? 'Upload a file and send a link. No install and no setup.'
        : 'Sign in, upload a file, and send a link. No install and no setup.';

  /* Feature tabs. */
  const [tab, setTab] = useState<FeatureTab>('share');
  const copy = FEATURE_COPY[tab];
  const Demo = FEATURE_DEMOS[tab];

  /* Journey layout. */
  const isWide = useMediaQuery('(min-width: 780px)');
  const pinned = !reduced && isWide;

  /* Developer tabs. */
  const [devTab, setDevTab] = useState<DevTab>('upload');
  const snippets = useMemo<Record<DevTab, string>>(
    () => ({
      upload: `curl -X POST "${origin}/api/upload" \\
  -H "Authorization: Bearer $SWOOPD_TOKEN" \\
  -F "file=@./screenshot.png"`,
      link: `curl -X POST "${origin}/api/user/urls" \\
  -H "Authorization: Bearer $SWOOPD_TOKEN" \\
  -H "Content-Type: application/json" \\
  -d '{"destination":"https://example.com/page","vanity":"launch"}'`,
      sharex: `{
  "Version": "14.0.0",
  "Name": "Swoopd",
  "DestinationType": "ImageUploader, FileUploader, TextUploader, URLShortener",
  "RequestMethod": "POST",
  "RequestURL": "${origin}/api/upload",
  "Headers": { "Authorization": "Bearer $SWOOPD_TOKEN" },
  "Body": "MultipartFormData",
  "FileFormName": "file",
  "URL": "$json:files[0].url$"
}`,
    }),
    [origin],
  );

  const sampleMax = Math.max(...SAMPLE_ACTIVITY);

  return (
    <div className="site theme-carbon" id="top">
      <a className="skip-link" href="#main">
        Skip to content
      </a>

      <header className={`site-head ${scrolled ? 'is-scrolled' : ''}`.trim()}>
        <div className="site-head-inner">
          <Logo />
          <nav className="site-nav" aria-label="Sections">
            {NAV.map((item) => (
              <a key={item.href} href={item.href}>
                {item.label}
              </a>
            ))}
          </nav>
          <div className="site-head-actions">
            {user ? (
              <Link to="/dashboard" className="btn btn-primary btn-sm">
                Open dashboard
              </Link>
            ) : (
              <>
                {signupOpen && (
                  <Link to="/login" className="site-link">
                    Sign in
                  </Link>
                )}
                <Link to={primaryCta.to} className="btn btn-primary btn-sm">
                  {primaryCta.label}
                </Link>
              </>
            )}
          </div>
          <button
            type="button"
            className="icon-btn site-menu-btn"
            aria-label={menuOpen ? 'Close menu' : 'Open menu'}
            aria-expanded={menuOpen}
            aria-controls="site-menu"
            onClick={() => setMenuOpen((value) => !value)}
          >
            {menuOpen ? <X size={20} aria-hidden="true" /> : <Menu size={20} aria-hidden="true" />}
          </button>
        </div>
        {menuOpen && (
          <div className="site-menu" id="site-menu">
            <nav aria-label="Sections">
              {NAV.map((item) => (
                <a key={item.href} href={item.href} onClick={() => setMenuOpen(false)}>
                  {item.label}
                </a>
              ))}
            </nav>
            <div className="site-menu-actions">
              {user ? (
                <Link to="/dashboard" className="btn btn-primary" onClick={() => setMenuOpen(false)}>
                  Open dashboard
                </Link>
              ) : (
                <>
                  {signupOpen && (
                    <Link to="/login" className="btn btn-ghost-light" onClick={() => setMenuOpen(false)}>
                      Sign in
                    </Link>
                  )}
                  <Link to={primaryCta.to} className="btn btn-primary" onClick={() => setMenuOpen(false)}>
                    {primaryCta.label}
                  </Link>
                </>
              )}
            </div>
          </div>
        )}
      </header>

      <main id="main">
        {/* ------------------------------------------------------------ Hero */}
        <section className="hero" aria-labelledby="hero-title">
          <div className="hero-sun" aria-hidden="true" />
          <div className="hero-horizon" aria-hidden="true" />
          <div className="hero-word" aria-hidden="true">
            swoopd
          </div>
          <div className="hero-scene" aria-hidden="true">
            <HeroCanvas variant="hero" />
          </div>
          <div className="hero-inner">
            <p className="hero-kicker">
              <span className="kicker-dot" aria-hidden="true" />
              Hosted file sharing
            </p>
            <h1 id="hero-title">
              Your files.
              <br />
              At full <span className="hero-accent">tilt.</span>
            </h1>
            <p className="hero-lead">{heroLead}</p>
            <div className="hero-actions">
              <Link to={primaryCta.to} className="btn btn-primary btn-lg">
                {primaryCta.label} <ArrowRight size={17} aria-hidden="true" />
              </Link>
              <a href="#features" className="btn btn-ghost-light btn-lg">
                See how it works
              </a>
            </div>
            {signupOpen && !user && (
              <p className="hero-register">
                Already have an account? <Link to="/login">Sign in</Link>
              </p>
            )}
            <ul className="hero-facts" aria-label="At a glance">
              <li>No install needed</li>
              <li>Private until you share</li>
              <li>Short links and bio pages</li>
            </ul>
          </div>
          <div className="hero-foot">
            <span className="hero-status">
              <span className="status-dot" aria-hidden="true" />
              {initialized
                ? `Hosted on Swoopd v${version}.`
                : `Swoopd v${version} is ready for setup.`}
            </span>
            <a href="#features" className="hero-scroll">
              Scroll <ArrowDown size={14} aria-hidden="true" />
            </a>
          </div>
        </section>

        {/* -------------------------------------------------------- Features */}
        <section id="features" className="section section-ash theme-ash" aria-labelledby="features-title">
          <div className="wrap">
            <Heading
              id="features-title"
              label="Inside Swoopd"
              title="Every upload, under your control."
              lead="Share, organize, and lock your files. Pick a tab and try the sample controls; nothing leaves this page."
            />

            <div className="feature-tabs" role="tablist" aria-label="Feature demos">
              {FEATURE_TABS.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  role="tab"
                  id={`feature-tab-${item.id}`}
                  aria-selected={tab === item.id}
                  aria-controls="feature-panel"
                  tabIndex={tab === item.id ? 0 : -1}
                  className="feature-tab"
                  onClick={() => setTab(item.id)}
                  onKeyDown={(event) => {
                    if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
                    event.preventDefault();
                    const index = FEATURE_TABS.findIndex((entry) => entry.id === tab);
                    const next =
                      FEATURE_TABS[(index + (event.key === 'ArrowRight' ? 1 : FEATURE_TABS.length - 1)) % FEATURE_TABS.length];
                    setTab(next.id);
                    document.getElementById(`feature-tab-${next.id}`)?.focus();
                  }}
                >
                  {item.label}
                </button>
              ))}
            </div>

            <div
              className="feature-panel"
              id="feature-panel"
              role="tabpanel"
              aria-labelledby={`feature-tab-${tab}`}
              key={tab}
            >
              <div className="feature-demo">
                <Demo />
              </div>
              <div className="feature-copy">
                <h3>{copy.heading}</h3>
                <p>{copy.body}</p>
                <ul className="check-list">
                  {copy.points.map((point) => (
                    <li key={point}>
                      <Check size={16} aria-hidden="true" />
                      <span>{point}</span>
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          </div>
        </section>

        {/* --------------------------------------------------------- Journey */}
        <JourneySection pinned={pinned} reduced={reduced} />

        {/* ---------------------------------------------------------- Sample */}
        <section id="sample" className="section section-ash theme-ash" aria-labelledby="sample-title">
          <div className="wrap">
            <Heading
              id="sample-title"
              label="Inside the dashboard"
              title="The overview, before you sign in."
              lead="Charts, storage split, and recent uploads come from your own data. This preview uses sample numbers and a sample instance name."
            />
            <div className="sample-sheet" data-reveal aria-label="Sample dashboard preview">
              <header className="sample-head">
                <div className="sample-head-title">
                  <span className="sample-brand">
                    <LogoMark size={22} /> Swoopd Studio
                  </span>
                  <h3>Overview</h3>
                </div>
                <span className="sample-stamp">Sample data</span>
              </header>

              <div className="sample-stats">
                <div>
                  <span>Files</span>
                  <strong>248</strong>
                  <em>14 uploaded this week</em>
                </div>
                <div>
                  <span>Storage</span>
                  <strong>3.3 GB</strong>
                  <em>of 10 GB quota</em>
                </div>
                <div>
                  <span>Views</span>
                  <strong>1,908</strong>
                  <em>public link opens</em>
                </div>
                <div>
                  <span>Downloads</span>
                  <strong>312</strong>
                  <em>direct downloads</em>
                </div>
              </div>

              <div className="sample-grid">
                <div className="sample-chart">
                  <div className="sample-chart-head">
                    <h4>Uploads, last 30 days</h4>
                    <span>56 uploads</span>
                  </div>
                  <div className="sample-bars" role="img" aria-label="Sample bar chart: 56 uploads over 30 days, busiest day has 5 uploads.">
                    {SAMPLE_ACTIVITY.map((value, index) => (
                      <span
                        key={index}
                        className={value > 0 ? 'has-uploads' : undefined}
                        style={{ height: `${Math.max(value > 0 ? 8 : 2, (value / sampleMax) * 100)}%` }}
                        title={`Day ${index + 1}: ${value} upload${value === 1 ? '' : 's'}`}
                      />
                    ))}
                  </div>
                  <div className="sample-axis" aria-hidden="true">
                    <span>30 days ago</span>
                    <span>Today</span>
                  </div>
                </div>

                <div className="sample-types">
                  <div className="sample-chart-head">
                    <h4>Storage by type</h4>
                    <span>3.3 GB</span>
                  </div>
                  <div className="sample-type-bar" aria-hidden="true">
                    {SAMPLE_TYPES.map((item) => (
                      <span key={item.kind} style={{ width: `${item.share}%`, background: item.color }} />
                    ))}
                  </div>
                  <ul>
                    {SAMPLE_TYPES.map((item) => (
                      <li key={item.kind}>
                        <span className="tag-dot" style={{ background: item.color }} aria-hidden="true" />
                        <span className="sample-type-name">{item.label}</span>
                        <span className="sample-type-count">{item.count} files</span>
                        <span className="sample-type-bytes">{item.bytes} MB</span>
                        <span className="sample-type-share">{item.share}%</span>
                      </li>
                    ))}
                  </ul>
                </div>
              </div>

              <div className="sample-recent">
                <div className="sample-chart-head">
                  <h4>Recent files</h4>
                  <span>Copy a link and go</span>
                </div>
                <ul>
                  {SAMPLE_RECENT.map((file) => (
                    <li key={file.name}>
                      <span className={`recent-icon kind-${file.kind}`} aria-hidden="true">
                        <KindIcon kind={file.kind} size={17} />
                      </span>
                      <span className="sample-recent-name">{file.name}</span>
                      <span className="sample-recent-meta">{file.meta}</span>
                      <span className="sample-recent-link mono">/u/k7Qm2xRp</span>
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          </div>
        </section>

        {/* -------------------------------------------------------- Workflow */}
        <section id="how" className="section section-carbon" aria-labelledby="how-title">
          <div className="wrap">
            <Heading
              id="how-title"
              label="Getting started"
              title="From sign-up to your first link."
              lead={howLead}
            />
            <ol className="steps">
              {steps.map((step, index) => (
                <li key={step.title} className="step" data-reveal>
                  <span className="step-num" aria-hidden="true">
                    {index + 1}
                  </span>
                  <div className="step-body">
                    <h3>{step.title}</h3>
                    <p>{step.body}</p>
                  </div>
                </li>
              ))}
            </ol>
          </div>
        </section>

        {/* -------------------------------------------------------- Bio page */}
        <section id="bio" className="section section-ash theme-ash" aria-labelledby="bio-title">
          <div className="wrap">
            <div className="bio-promo">
              <div className="bio-promo-copy" data-reveal>
                <p className="section-label">Link in bio</p>
                <h2 id="bio-title">One page for every link you share.</h2>
                <p className="section-lead">
                  Build a link-in-bio page with your avatar, badges, and links. Pick a gradient, an image, or a
                  live effect, then share one link from every profile.
                </p>
                <ul className="check-list">
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Links and social icons, each with its own click count</span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Gradients, solid colors, background images, and four motion effects</span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Typing line, badges, custom fonts, and three button styles</span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Your page opens at /bio/your-name, ready to share</span>
                  </li>
                </ul>
                <div className="dev-links">
                  <Link
                    to={user ? '/dashboard/bio' : signupOpen ? '/register' : initialized ? '/login' : '/setup'}
                    className="text-link"
                  >
                    {user ? 'Open the bio builder' : signupOpen ? 'Create your bio page' : 'Build your bio page'}{' '}
                    <ArrowUpRight size={14} aria-hidden="true" />
                  </Link>
                </div>
              </div>

              <div className="bio-promo-stage" data-reveal>
                <figure className="bio-promo-card">
                  <figcaption className="bio-promo-tag">Sample page</figcaption>
                  <div className="bio-promo-bg" aria-hidden="true" />
                  <div className="bio-promo-content">
                    <span className="bio-promo-avatar" aria-hidden="true">
                      M
                    </span>
                    <strong className="bio-promo-name">Mira Chen</strong>
                    <span className="bio-promo-typing">Designer · Maker · Streamer</span>
                    <ul className="bio-promo-badges" aria-label="Sample badges">
                      <li>Designer</li>
                      <li>Open for work</li>
                    </ul>
                    <div className="bio-promo-socials" aria-hidden="true">
                      <span><BioIcon name="x" size={15} /></span>
                      <span><BioIcon name="instagram" size={15} /></span>
                      <span><BioIcon name="youtube" size={15} /></span>
                      <span><BioIcon name="github" size={15} /></span>
                    </div>
                    <ul className="bio-promo-links" aria-label="Sample links">
                      <li>
                        <span className="bio-promo-link-icon"><BioIcon name="link" size={14} /></span>
                        <span className="bio-promo-link-text"><strong>Portfolio</strong><span>Recent work and case studies</span></span>
                        <ArrowUpRight size={14} aria-hidden="true" />
                      </li>
                      <li>
                        <span className="bio-promo-link-icon"><BioIcon name="youtube" size={14} /></span>
                        <span className="bio-promo-link-text"><strong>Latest video</strong><span>Behind the scenes</span></span>
                        <ArrowUpRight size={14} aria-hidden="true" />
                      </li>
                      <li>
                        <span className="bio-promo-link-icon"><BioIcon name="mail" size={14} /></span>
                        <span className="bio-promo-link-text"><strong>Newsletter</strong><span>One letter a month</span></span>
                        <ArrowUpRight size={14} aria-hidden="true" />
                      </li>
                    </ul>
                  </div>
                </figure>
                <p className="bio-promo-url">
                  One link: <span className="mono">/bio/mira</span>
                </p>
              </div>
            </div>
          </div>
        </section>

        {/* ------------------------------------------------------ Developers */}
        <section id="developers" className="section section-carbon section-dev" aria-labelledby="dev-title">
          <div className="wrap">
            <div className="dev-grid">
              <div className="dev-copy" data-reveal>
                <p className="section-label">Developers</p>
                <h2 id="dev-title">A small API that stays out of your way.</h2>
                <p className="section-lead">
                  Every account has a bearer token. Upload from cURL, CI, or ShareX. Everything the dashboard
                  does is the same API your scripts call.
                </p>
                <ul className="check-list check-list-dark">
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>
                      <span className="mono">Authorization: Bearer &lt;token&gt;</span> or{' '}
                      <span className="mono">X-API-Token</span>
                    </span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Upload headers for passwords, expiry, view limits, and folders</span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Per-account tokens you can rotate without touching your password</span>
                  </li>
                  <li>
                    <Check size={16} aria-hidden="true" />
                    <span>Importable ShareX .sxcu config built for this site</span>
                  </li>
                </ul>
                <div className="dev-links">
                  <Link
                    to={user ? '/dashboard/api' : signupOpen ? '/register' : initialized ? '/login' : '/setup'}
                    className="text-link text-link-light"
                  >
                    Token and uploaders in the dashboard <ArrowUpRight size={14} aria-hidden="true" />
                  </Link>
                </div>
              </div>

              <div className="dev-code" data-reveal>
                <div className="code-tabs" role="tablist" aria-label="API examples">
                  {DEV_TABS.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      role="tab"
                      id={`dev-tab-${item.id}`}
                      aria-selected={devTab === item.id}
                      aria-controls="dev-code-panel"
                      tabIndex={devTab === item.id ? 0 : -1}
                      className="code-tab"
                      onClick={() => setDevTab(item.id)}
                      onKeyDown={(event) => {
                        if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
                        event.preventDefault();
                        const index = DEV_TABS.findIndex((entry) => entry.id === devTab);
                        const next =
                          DEV_TABS[(index + (event.key === 'ArrowRight' ? 1 : DEV_TABS.length - 1)) % DEV_TABS.length];
                        setDevTab(next.id);
                        document.getElementById(`dev-tab-${next.id}`)?.focus();
                      }}
                    >
                      {item.label}
                    </button>
                  ))}
                </div>
                <div className="code-block" id="dev-code-panel" role="tabpanel" aria-labelledby={`dev-tab-${devTab}`}>
                  <div className="code-block-head">
                    <span className="mono">
                      {devTab === 'upload'
                        ? 'POST /api/upload'
                        : devTab === 'link'
                          ? 'POST /api/user/urls'
                          : 'swoopd.sxcu'}
                    </span>
                    <CopyButton text={snippets[devTab]} label="Copy" copiedLabel="Copied" className="copy-btn-dark" />
                  </div>
                  <pre>
                    <code>{snippets[devTab]}</code>
                  </pre>
                </div>
                <p className="dev-foot">
                  Upload headers: <span className="mono">X-Swoopd-Password</span>,{' '}
                  <span className="mono">X-Swoopd-Deletes-At</span>, <span className="mono">X-Swoopd-Max-Views</span>,{' '}
                  <span className="mono">X-Swoopd-Folder</span>, <span className="mono">X-Swoopd-No-Json</span>.
                </p>
              </div>
            </div>
          </div>
        </section>

        {/* ------------------------------------------------------------- Why */}
        <section id="why" className="section section-ash theme-ash" aria-labelledby="why-title">
          <div className="wrap">
            <Heading
              id="why-title"
              label="Why Swoopd"
              title="Hosted, so you can just share."
              lead="Swoopd runs on this server for you. You get an account, storage, and links without installing or managing anything."
            />

            <div className="ops-three">
              <article data-reveal>
                <span className="ops-icon" aria-hidden="true">
                  <Rocket size={20} />
                </span>
                <h3>Ready in a minute</h3>
                <p>Your dashboard is ready as soon as you sign in. No install, no server, and no updates to manage.</p>
              </article>
              <article data-reveal>
                <span className="ops-icon" aria-hidden="true">
                  <ShieldCheck size={20} />
                </span>
                <h3>Private until you share</h3>
                <p>Only you can see your files until you send a link. Add a password, an expiry date, or a view limit to any file.</p>
              </article>
              <article data-reveal>
                <span className="ops-icon" aria-hidden="true">
                  <TimerReset size={20} />
                </span>
                <h3>Cleans up after itself</h3>
                <p>Expired files and links are removed on a timer, so your account stays tidy.</p>
              </article>
            </div>

            <div className="ops-grid">
              <div className="ops-card" data-reveal>
                <h3>What your account includes</h3>
                <ul className="ops-facts">
                  <li>
                    <Check size={15} aria-hidden="true" /> Clean <span className="mono">/u/</span> links and short{' '}
                    <span className="mono">/go/</span> links with click counts
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> Folders, tags, search, and a dashboard on any screen
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> A link-in-bio page for your social profiles
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> A personal API token for cURL, CI, and ShareX
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> Passwords, expiry dates, and view limits on every file
                  </li>
                </ul>
              </div>

              <div className="ops-card" data-reveal>
                <h3>Safe by default</h3>
                <ul className="ops-facts">
                  <li>
                    <Lock size={15} aria-hidden="true" /> Files stay private to your account until you share a link
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> No ads, no trackers, and no external services
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> Wrong passwords are rate limited per address
                  </li>
                  <li>
                    <Check size={15} aria-hidden="true" /> Passwords are hashed with Argon2, never stored as text
                  </li>
                </ul>
              </div>
            </div>
          </div>
        </section>

        {/* ------------------------------------------------------------- CTA */}
        <section id="start" className="section section-cta" aria-labelledby="cta-title">
          <span className="cta-sun" aria-hidden="true" />
          <span className="cta-word" aria-hidden="true">
            swoopd
          </span>
          <div className="wrap cta-inner">
            <p className="section-label">Ready when you are</p>
            <h2 id="cta-title">Your first link is one minute away.</h2>
            <p className="section-lead">{ctaLead}</p>
            <div className="hero-actions cta-actions">
              <Link to={primaryCta.to} className="btn btn-primary btn-lg">
                {primaryCta.label} <ArrowRight size={17} aria-hidden="true" />
              </Link>
              {signupOpen && !user ? (
                <Link to="/login" className="btn btn-ghost-light btn-lg">
                  Sign in
                </Link>
              ) : (
                <a href="#developers" className="btn btn-ghost-light btn-lg">
                  Explore the API
                </a>
              )}
            </div>
            <p className="cta-note">
              <Lock size={14} aria-hidden="true" /> Your files stay private until you share a link.
            </p>
          </div>
        </section>
      </main>

      <footer className="site-foot">
        <div className="wrap site-foot-inner">
          <div className="site-foot-brand">
            <Logo />
            <p>Hosted file sharing · No install needed</p>
          </div>
          <nav className="site-foot-nav" aria-label="Footer">
            {NAV.map((item) => (
              <a key={item.href} href={item.href}>
                {item.label}
              </a>
            ))}
            <Link to={primaryCta.to}>{primaryCta.label}</Link>
            <Link to="/terms">Terms</Link>
            <Link to="/privacy">Privacy</Link>
            <Link to="/contact">Contact</Link>
          </nav>
          <p className="site-foot-version">
            <Terminal size={14} aria-hidden="true" /> Swoopd v{version}
          </p>
        </div>
      </footer>
    </div>
  );
}
