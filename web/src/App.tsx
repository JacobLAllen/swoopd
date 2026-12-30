import type { ReactNode } from 'react';
import { useEffect, useState } from 'react';
import { Navigate, Route, Routes, useLocation } from 'react-router-dom';
import { useAuth } from './lib/auth';
import { LogoMark } from './components/Logo';
import { Spinner } from './components/Bits';
import { resolveBioDomain, type BioPublic } from './api';
import { LandingPage } from './pages/LandingPage';
import { BioPage, BioSlugRoute } from './pages/BioPage';
import { LoginPage } from './pages/LoginPage';
import { RegisterPage } from './pages/RegisterPage';
import { SetupPage } from './pages/SetupPage';
import { ForgotPage } from './pages/ForgotPage';
import { ResetPage } from './pages/ResetPage';
import { VerifyEmailPage } from './pages/VerifyEmailPage';
import { LegalPage } from './pages/LegalPage';
import { NotFoundPage } from './pages/NotFoundPage';
import { DashboardLayout } from './pages/dashboard/DashboardLayout';
import { OverviewPage } from './pages/dashboard/OverviewPage';
import { FilesPage } from './pages/dashboard/FilesPage';
import { LinksPage } from './pages/dashboard/LinksPage';
import { FoldersPage } from './pages/dashboard/FoldersPage';
import { TagsPage } from './pages/dashboard/TagsPage';
import { ApiPage } from './pages/dashboard/ApiPage';
import { BioBuilderPage } from './pages/dashboard/BioBuilderPage';
import { SystemPage } from './pages/dashboard/SystemPage';
import { SettingsPage } from './pages/dashboard/SettingsPage';
import { UsersPage } from './pages/dashboard/UsersPage';

function BootScreen() {
  return (
    <div className="boot-screen theme-carbon">
      <LogoMark size={40} />
      <Spinner size={20} />
      <span className="sr-only">Loading Swoopd</span>
    </div>
  );
}

function ServerDown() {
  return (
    <div className="boot-screen theme-carbon">
      <LogoMark size={40} />
      <h1>Cannot reach Swoopd</h1>
      <p>The server did not answer. Check that it is running, then try again.</p>
      <button type="button" className="btn btn-primary" onClick={() => window.location.reload()}>
        Try again
      </button>
    </div>
  );
}

function RequireUser({ children }: { children: ReactNode }) {
  const { user, setup } = useAuth();
  const location = useLocation();
  if (setup && !setup.initialized) return <Navigate to="/setup" replace />;
  if (!user) {
    return <Navigate to="/login" replace state={{ from: `${location.pathname}${location.search}` }} />;
  }
  return <>{children}</>;
}

function AdminOnly({ children }: { children: ReactNode }) {
  const { user } = useAuth();
  if (!user) return <Navigate to="/login" replace />;
  if (user.role !== 'admin') return <Navigate to="/dashboard" replace />;
  return <>{children}</>;
}

function LoginRoute() {
  const { user, setup } = useAuth();
  if (setup && !setup.initialized) return <Navigate to="/setup" replace />;
  if (user) return <Navigate to="/dashboard" replace />;
  return <LoginPage />;
}

function RegisterRoute() {
  const { user, setup } = useAuth();
  if (setup && !setup.initialized) return <Navigate to="/setup" replace />;
  if (user) return <Navigate to="/dashboard" replace />;
  if (setup && !setup.registrationEnabled && !setup.inviteRegistrationEnabled) {
    return <Navigate to="/login" replace />;
  }
  return <RegisterPage />;
}

function SetupRoute() {
  const { user, setup } = useAuth();
  if (setup?.initialized) return <Navigate to={user ? '/dashboard' : '/login'} replace />;
  return <SetupPage />;
}

/**
 * The home route. When the current hostname is a connected bio domain, its
 * bio page opens at the root. Every other host gets the landing page.
 */
function HomeRoute() {
  const [bio, setBio] = useState<BioPublic | null>(null);
  const [checking, setChecking] = useState(true);

  useEffect(() => {
    const controller = new AbortController();
    resolveBioDomain(controller.signal)
      .then((result) => {
        setBio(result);
        setChecking(false);
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        setChecking(false);
      });
    return () => controller.abort();
  }, []);

  if (checking) return <BootScreen />;
  if (bio) return <BioPage data={bio} />;
  return <LandingPage />;
}

export function App() {
  const { ready, setup } = useAuth();

  if (!ready) return <BootScreen />;
  if (!setup) return <ServerDown />;

  return (
    <Routes>
      <Route path="/" element={<HomeRoute />} />
      <Route path="/bio/:slug" element={<BioSlugRoute />} />
      <Route path="/login" element={<LoginRoute />} />
      <Route path="/register" element={<RegisterRoute />} />
      <Route path="/setup" element={<SetupRoute />} />
      <Route path="/forgot" element={<ForgotPage />} />
      <Route path="/reset" element={<ResetPage />} />
      <Route path="/verify-email" element={<VerifyEmailPage />} />
      <Route path="/terms" element={<LegalPage kind="terms" />} />
      <Route path="/privacy" element={<LegalPage kind="privacy" />} />
      <Route path="/contact" element={<LegalPage kind="contact" />} />
      <Route
        path="/dashboard"
        element={
          <RequireUser>
            <DashboardLayout />
          </RequireUser>
        }
      >
        <Route index element={<OverviewPage />} />
        <Route path="files" element={<FilesPage />} />
        <Route path="links" element={<LinksPage />} />
        <Route path="folders" element={<FoldersPage />} />
        <Route path="tags" element={<TagsPage />} />
        <Route path="api" element={<ApiPage />} />
        <Route path="bio" element={<BioBuilderPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route
          path="system"
          element={
            <AdminOnly>
              <SystemPage />
            </AdminOnly>
          }
        />
        <Route
          path="users"
          element={
            <AdminOnly>
              <UsersPage />
            </AdminOnly>
          }
        />
        <Route path="*" element={<Navigate to="/dashboard" replace />} />
      </Route>
      <Route path="*" element={<NotFoundPage />} />
    </Routes>
  );
}
