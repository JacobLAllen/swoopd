import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router-dom';
import '@fontsource-variable/syne';
import '@fontsource-variable/dm-sans';
import '@fontsource-variable/jetbrains-mono';
import './styles/base.css';
import './styles/landing.css';
import './styles/auth.css';
import './styles/dashboard.css';
import './styles/bio.css';
import { App } from './App';
import { ThemeProvider } from './lib/theme';
import { ToastProvider } from './lib/toast';
import { AuthProvider } from './lib/auth';

// Temporary test break: this type error must fail the Dashboard build check.
const brokenDashboardBuild: number = 'broken';
void brokenDashboardBuild;

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <BrowserRouter>
      <ThemeProvider>
        <ToastProvider>
          <AuthProvider>
            <App />
          </AuthProvider>
        </ToastProvider>
      </ThemeProvider>
    </BrowserRouter>
  </StrictMode>,
);
