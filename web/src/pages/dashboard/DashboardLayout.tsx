import { useCallback, useEffect, useMemo, useState } from 'react';
import { NavLink, Outlet, useLocation, useNavigate } from 'react-router-dom';
import {
  Contact,
  Folder as FolderIcon,
  FolderOpen,
  KeyRound,
  LayoutDashboard,
  Link2,
  LogOut,
  Mail,
  Menu,
  ServerCog,
  Settings,
  Tags,
  UploadCloud,
  Users,
  X,
} from 'lucide-react';
import { Logo } from '../../components/Logo';
import { Spinner } from '../../components/Bits';
import { ThemeSwitch } from '../../components/ThemeSwitch';
import { HeroCanvas } from '../../three/scenes';
import { UploadDialog } from './UploadDialog';
import { DashboardContext, type DashboardContextValue } from './DashboardContext';
import { ApiError, resendVerification } from '../../api';
import { useAuth } from '../../lib/auth';

const NAV_ICONS = {
  overview: LayoutDashboard,
  files: FolderOpen,
  links: Link2,
  folders: FolderIcon,
  tags: Tags,
  bio: Contact,
  api: KeyRound,
  users: Users,
  system: ServerCog,
  settings: Settings,
};

interface NavItem {
  to: string;
  label: string;
  icon: keyof typeof NAV_ICONS;
  end?: boolean;
}

export function DashboardLayout() {
  const { user, setup, signOut, refreshUser } = useAuth();
  const navigate = useNavigate();
  const location = useLocation();
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [upload, setUpload] = useState<{ folderId?: string } | null>(null);
  const [dataVersion, setDataVersion] = useState(0);
  const [verifyBusy, setVerifyBusy] = useState(false);
  const [verifySent, setVerifySent] = useState(false);
  const [verifyError, setVerifyError] = useState<string | null>(null);

  const instanceName = setup?.instanceName && setup.instanceName !== 'Swoopd' ? setup.instanceName : 'Swoopd';

  const nav = useMemo<NavItem[]>(() => {
    const items: NavItem[] = [
      { to: '/dashboard', label: 'Overview', icon: 'overview', end: true },
      { to: '/dashboard/files', label: 'Files', icon: 'files' },
      { to: '/dashboard/links', label: 'Links', icon: 'links' },
      { to: '/dashboard/folders', label: 'Folders', icon: 'folders' },
      { to: '/dashboard/tags', label: 'Tags', icon: 'tags' },
      { to: '/dashboard/bio', label: 'Bio page', icon: 'bio' },
      { to: '/dashboard/api', label: 'API & uploaders', icon: 'api' },
    ];
    if (user?.role === 'admin') {
      items.push({ to: '/dashboard/users', label: 'Users', icon: 'users' });
      items.push({ to: '/dashboard/system', label: 'System', icon: 'system' });
    }
    items.push({ to: '/dashboard/settings', label: 'Settings', icon: 'settings' });
    return items;
  }, [user?.role]);

  useEffect(() => {
    setDrawerOpen(false);
  }, [location.pathname]);

  useEffect(() => {
    if (!drawerOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setDrawerOpen(false);
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [drawerOpen]);

  const openUpload = useCallback((folderId?: string) => setUpload({ folderId }), []);
  const notifyDataChanged = useCallback(() => setDataVersion((value) => value + 1), []);

  const context = useMemo<DashboardContextValue>(
    () => ({ openUpload, refreshUser, dataVersion, notifyDataChanged }),
    [openUpload, refreshUser, dataVersion, notifyDataChanged],
  );

  const handleSignOut = async () => {
    await signOut();
    navigate('/', { replace: true });
  };

  const resendEmail = async () => {
    if (verifyBusy) return;
    setVerifyBusy(true);
    setVerifyError(null);
    try {
      await resendVerification();
      setVerifySent(true);
    } catch (caught) {
      setVerifyError(caught instanceof ApiError ? caught.message : 'Could not send the email. Try again.');
    } finally {
      setVerifyBusy(false);
    }
  };

  if (!user) return null;

  return (
    <div className="dash">
      <a className="skip-link" href="#dash-main">
        Skip to content
      </a>

      <aside
        id="dash-side"
        className={`side theme-carbon ${drawerOpen ? 'is-open' : ''}`.trim()}
        aria-label="Dashboard"
      >
        <div className="side-head">
          <Logo to="/dashboard" />
          <button
            type="button"
            className="icon-btn side-close"
            onClick={() => setDrawerOpen(false)}
            aria-label="Close menu"
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>
        <p className="side-instance" title="This instance">
          {instanceName}
        </p>
        <nav className="side-nav" aria-label="Main">
          {nav.map((item) => {
            const Icon = NAV_ICONS[item.icon];
            return (
              <NavLink
                key={item.to}
                to={item.to}
                end={item.end}
                className={({ isActive }) => `side-link ${isActive ? 'is-active' : ''}`.trim()}
              >
                <Icon size={18} aria-hidden="true" />
                <span>{item.label}</span>
              </NavLink>
            );
          })}
        </nav>
        {/* A quiet ambient scene that fills the space above the account card. */}
        <div className="side-scene" aria-hidden="true">
          <span className="side-sun" />
          <HeroCanvas variant="auth" />
        </div>
        <div className="side-foot">
          <div className="side-user">
            <span className="avatar" aria-hidden="true">
              {user.username.slice(0, 1).toUpperCase()}
            </span>
            <span className="side-user-text">
              <strong>{user.username}</strong>
              <span>{user.role === 'admin' ? 'Admin' : 'Member'}</span>
            </span>
          </div>
          <ThemeSwitch className="theme-switch-side" />
          <button type="button" className="side-logout" onClick={handleSignOut}>
            <LogOut size={16} aria-hidden="true" /> Log out
          </button>
        </div>
      </aside>

      {drawerOpen && (
        <button
          type="button"
          className="side-backdrop"
          onClick={() => setDrawerOpen(false)}
          aria-label="Close menu"
          tabIndex={-1}
        />
      )}

      <div className="dash-column">
        <header className="topbar theme-carbon">
          <button
            type="button"
            className="icon-btn"
            onClick={() => setDrawerOpen(true)}
            aria-label="Open menu"
            aria-controls="dash-side"
            aria-expanded={drawerOpen}
          >
            <Menu size={20} aria-hidden="true" />
          </button>
          <span className="topbar-name">{instanceName}</span>
          <button type="button" className="btn btn-primary btn-sm" onClick={() => openUpload()}>
            <UploadCloud size={15} aria-hidden="true" /> Upload
          </button>
        </header>
        <main className="dash-main" id="dash-main" tabIndex={-1}>
          <div className="dash-inner">
            {user.email && !user.emailVerified && setup?.emailEnabled && (
              <div className="verify-banner" role="status">
                <Mail size={17} aria-hidden="true" />
                <div className="verify-banner-text">
                  <p>
                    Verify <strong>{user.email}</strong> so you can reset your password if you forget it.
                    {verifySent && ' A new link is on its way.'}
                  </p>
                  {verifyError && <p className="verify-banner-error">{verifyError}</p>}
                </div>
                <div className="verify-banner-actions">
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    onClick={() => void resendEmail()}
                    disabled={verifyBusy}
                  >
                    {verifyBusy ? <Spinner size={14} /> : verifySent ? 'Send again' : 'Resend email'}
                  </button>
                  <NavLink to="/dashboard/settings" className="btn btn-sm btn-ghost">
                    Settings
                  </NavLink>
                </div>
              </div>
            )}
            <DashboardContext.Provider value={context}>
              <Outlet />
            </DashboardContext.Provider>
          </div>
        </main>
      </div>

      <UploadDialog
        open={upload !== null}
        initialFolder={upload?.folderId}
        onClose={() => setUpload(null)}
        onUploaded={() => {
          notifyDataChanged();
          void refreshUser();
        }}
      />
    </div>
  );
}
