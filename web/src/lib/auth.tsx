import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';
import * as api from '../api';
import type { SetupStatus, User } from '../api';

interface AuthValue {
  ready: boolean;
  setup: SetupStatus | null;
  setupFailed: boolean;
  user: User | null;
  signIn: (user: User) => void;
  signOut: () => Promise<void>;
  refreshSetup: () => Promise<SetupStatus | null>;
  refreshUser: () => Promise<void>;
  applyUser: (user: User) => void;
}

const AuthContext = createContext<AuthValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [setupFailed, setSetupFailed] = useState(false);
  const [user, setUser] = useState<User | null>(null);

  const load = useCallback(async () => {
    setSetupFailed(false);
    try {
      const [status, me] = await Promise.all([
        api.getSetup(),
        api.getMe().catch(() => null),
      ]);
      setSetup(status);
      setUser((current) => {
        // If a sign-in raced this call, keep the newer user.
        return current ?? me;
      });
    } catch {
      setSetupFailed(true);
    } finally {
      setReady(true);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const onUnauthorized = () => setUser(null);
    window.addEventListener('swoopd:unauthorized', onUnauthorized);
    return () => window.removeEventListener('swoopd:unauthorized', onUnauthorized);
  }, []);

  const refreshSetup = useCallback(async () => {
    try {
      const status = await api.getSetup();
      setSetup(status);
      setSetupFailed(false);
      return status;
    } catch {
      return null;
    }
  }, []);

  const refreshUser = useCallback(async () => {
    try {
      const me = await api.getMe();
      setUser(me);
    } catch (error) {
      if (error instanceof api.ApiError && error.status === 401) setUser(null);
    }
  }, []);

  const signIn = useCallback((next: User) => setUser(next), []);
  const applyUser = useCallback((next: User) => setUser(next), []);

  const signOut = useCallback(async () => {
    try {
      await api.logout();
    } catch {
      // The session may already be gone.
    }
    setUser(null);
  }, []);

  const value = useMemo<AuthValue>(
    () => ({ ready, setup, setupFailed, user, signIn, signOut, refreshSetup, refreshUser, applyUser }),
    [ready, setup, setupFailed, user, signIn, signOut, refreshSetup, refreshUser, applyUser],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthValue {
  const value = useContext(AuthContext);
  if (!value) throw new Error('useAuth must be used inside AuthProvider');
  return value;
}

export function brandTitle(instanceName: string | undefined): string {
  if (!instanceName || instanceName === 'Swoopd') return 'Swoopd';
  return `${instanceName} · Swoopd`;
}

/** Set the document title for the current page: "Files · Swoopd Studio · Swoopd". */
export function useTitle(title?: string): void {
  const { setup } = useAuth();
  const brand = brandTitle(setup?.instanceName);
  useEffect(() => {
    document.title = title ? `${title} · ${brand}` : brand;
  }, [title, brand]);
}
