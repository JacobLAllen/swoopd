import { createContext, useContext } from 'react';

export interface DashboardContextValue {
  /** Open the upload dialog, optionally with a folder preselected. */
  openUpload: (folderId?: string) => void;
  /** Reload the signed-in user (counts and quota). */
  refreshUser: () => Promise<void>;
  /** Changes each time an upload finishes, so pages can refetch. */
  dataVersion: number;
  /** Call after a change that other pages should see. */
  notifyDataChanged: () => void;
}

export const DashboardContext = createContext<DashboardContextValue | null>(null);

export function useDashboard(): DashboardContextValue {
  const value = useContext(DashboardContext);
  if (!value) throw new Error('useDashboard must be used inside the dashboard layout');
  return value;
}
