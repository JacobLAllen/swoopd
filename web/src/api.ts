export type Role = 'admin' | 'user';

export interface User {
  id: string;
  username: string;
  role: Role;
  quotaBytes: number | null;
  createdAt: string;
  twoFactorEnabled: boolean;
  email: string | null;
  emailVerified: boolean;
  usedBytes: number;
  fileCount: number;
}

export interface SetupStatus {
  initialized: boolean;
  instanceName: string;
  registrationEnabled: boolean;
  /** True when an invite code can be used, even if open sign-up is off. */
  inviteRegistrationEnabled: boolean;
  /** True when SMTP is configured, so password resets and verification emails work. */
  emailEnabled: boolean;
  maxUploadBytes: number;
  maxUploadMb: number;
  version: string;
}

export interface Tag {
  id: string;
  name: string;
  color: string;
  fileCount?: number;
  createdAt?: string;
}

export interface Folder {
  id: string;
  name: string;
  color: string;
  createdAt: string;
  fileCount: number;
  totalBytes: number;
}

export interface FileItem {
  id: string;
  folderId: string | null;
  folderName: string | null;
  name: string;
  originalName: string;
  extension: string;
  mime: string;
  size: number;
  width: number | null;
  height: number | null;
  passwordProtected: boolean;
  maxViews: number | null;
  views: number;
  downloads: number;
  createdAt: string;
  expiresAt: string | null;
  tags: Tag[];
  url: string;
  thumbnailUrl: string;
  rawUrl: string;
}

export interface UrlItem {
  id: string;
  code: string;
  destination: string;
  passwordProtected: boolean;
  maxViews: number | null;
  views: number;
  enabled: boolean;
  createdAt: string;
  expiresAt: string | null;
  url: string;
}

export interface ActivityPoint {
  date: string;
  uploads: number;
  bytes: number;
}

export interface TypeStat {
  kind: string;
  count: number;
  bytes: number;
}

export interface UserStats {
  files: number;
  bytes: number;
  urls: number;
  folders: number;
  views: number;
  downloads: number;
  uploadsThisWeek: number;
  activity: ActivityPoint[];
  byType: TypeStat[];
  recentFiles: FileItem[];
}

export interface ServerSettings {
  instanceName: string;
  registrationEnabled: boolean;
  defaultQuotaBytes: number | null;
  requireAdmin2fa: boolean;
  emailEnabled: boolean;
  operatorName: string;
  contactEmail: string | null;
  termsText: string;
  privacyText: string;
  legalUpdatedAt: string | null;
  maxUploadBytes: number;
  maxUploadMb: number;
  version: string;
  fileCount: number;
  userCount: number;
  storageBytes: number;
}

export interface FileList {
  files: FileItem[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

export interface UploadResponse {
  files: FileItem[];
  deletesAt: string | null;
}

export class ApiError extends Error {
  status: number;
  code: number | null;
  retryAfter: number | null;

  constructor(message: string, status: number, code: number | null = null, retryAfter: number | null = null) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.retryAfter = retryAfter;
  }
}

function readError(status: number, raw: string, retryHeader: string | null): ApiError {
  let message = `Request failed (${status}). Try again.`;
  let code: number | null = null;
  try {
    const data = JSON.parse(raw) as { error?: unknown; code?: unknown };
    if (typeof data.error === 'string') {
      const split = data.error.indexOf(': ');
      message = split >= 0 ? data.error.slice(split + 2) : data.error;
    }
    if (typeof data.code === 'number') code = data.code;
  } catch {
    // Not JSON. Keep the generic message.
  }
  let retryAfter: number | null = null;
  if (retryHeader && !Number.isNaN(Number(retryHeader))) retryAfter = Number(retryHeader);
  if (status === 429) {
    message = retryAfter
      ? `Too many attempts. Try again in ${retryAfter} second${retryAfter === 1 ? '' : 's'}.`
      : 'Too many attempts. Wait a minute and try again.';
  }
  return new ApiError(message, status, code, retryAfter);
}

interface RequestOptions {
  method?: string;
  body?: unknown;
  signal?: AbortSignal;
  confirmToken?: string;
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const headers: Record<string, string> = {};
  let body: BodyInit | undefined;
  if (options.body !== undefined) {
    headers['Content-Type'] = 'application/json';
    body = JSON.stringify(options.body);
  }
  if (options.confirmToken) headers['X-Swoopd-Confirm'] = options.confirmToken;
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method: options.method ?? (body !== undefined ? 'POST' : 'GET'),
      headers,
      body,
      credentials: 'same-origin',
      signal: options.signal,
    });
  } catch (error) {
    if ((error as Error).name === 'AbortError') throw error;
    throw new ApiError('Could not reach the server. Check your connection and try again.', 0);
  }

  const text = await response.text();
  if (!response.ok) {
    const error = readError(response.status, text, response.headers.get('Retry-After'));
    if (
      response.status === 401 &&
      !path.startsWith('/auth/') &&
      path !== '/setup'
    ) {
      window.dispatchEvent(new Event('swoopd:unauthorized'));
    }
    throw error;
  }
  if (!text) return undefined as T;
  return JSON.parse(text) as T;
}

/* ---------------------------------------------------------------- setup -- */

export function getSetup(): Promise<SetupStatus> {
  return request<SetupStatus>('/setup');
}

export function createSetup(
  username: string,
  password: string,
  instanceName: string,
  registrationEnabled = false,
  contactEmail?: string,
): Promise<{ user: User; token: string }> {
  return request('/setup', {
    method: 'POST',
    body: {
      username,
      password,
      instance_name: instanceName.trim() || undefined,
      registration_enabled: registrationEnabled,
      contact_email: contactEmail?.trim() || undefined,
    },
  });
}

/* ---------------------------------------------------------------- legal -- */

export interface LegalInfo {
  instanceName: string;
  operatorName: string;
  contactEmail: string | null;
  termsText: string;
  privacyText: string;
  updatedAt: string | null;
  emailEnabled: boolean;
}

export function getLegal(signal?: AbortSignal): Promise<LegalInfo> {
  return request('/legal', { signal });
}

/* ----------------------------------------------------------------- auth -- */

export interface AuthResult {
  user: User;
  token: string;
  twoFactorRequired?: false;
}

export interface TwoFactorChallenge {
  twoFactorRequired: true;
  challenge: string;
}

export type LoginResult = AuthResult | TwoFactorChallenge;

export function login(username: string, password: string): Promise<LoginResult> {
  return request('/auth/login', { method: 'POST', body: { username, password } });
}

/** Second sign-in step: a code from the authenticator app or one recovery code. */
export function loginTwoFactor(challenge: string, code: string): Promise<AuthResult> {
  return request('/auth/login/2fa', { method: 'POST', body: { challenge, code } });
}

export function register(
  username: string,
  password: string,
  invite?: string,
  email?: string,
  acceptTerms = true,
): Promise<AuthResult> {
  return request('/auth/register', {
    method: 'POST',
    body: {
      username,
      password,
      invite: invite?.trim() || undefined,
      email: email?.trim() || undefined,
      acceptTerms,
    },
  });
}

/** Ask for a password reset link. The server answers the same way for every address. */
export function forgotPassword(email: string): Promise<{ success: boolean }> {
  return request('/auth/forgot', { method: 'POST', body: { email } });
}

/** Set a new password from an email link. Sign in again with the new password. */
export function resetPassword(token: string, password: string): Promise<{ success: boolean }> {
  return request('/auth/reset', { method: 'POST', body: { token, password } });
}

export function verifyEmail(token: string): Promise<{ success: boolean }> {
  return request('/auth/verify-email', { method: 'POST', body: { token } });
}

export function logout(): Promise<{ success: boolean }> {
  return request('/auth/logout', { method: 'POST' });
}

export function getMe(signal?: AbortSignal): Promise<User> {
  return request('/auth/me', { signal });
}

export interface ProfileUpdate {
  username?: string;
  currentPassword?: string;
  newPassword?: string;
}

export function updateMe(body: ProfileUpdate): Promise<User> {
  return request('/user', { method: 'PATCH', body });
}

export interface IdentityConfirmResult {
  confirmToken: string;
  expiresIn: number;
}

/** Verify the current password (and authenticator code) before a high-impact action. */
export function confirmIdentity(password: string, code?: string): Promise<IdentityConfirmResult> {
  return request('/user/confirm', { method: 'POST', body: { password, code: code?.trim() || undefined } });
}

export function getToken(confirmToken: string): Promise<{ token: string }> {
  return request('/user/token', { confirmToken });
}

export function rotateToken(confirmToken: string): Promise<{ token: string }> {
  return request('/user/token/rotate', { method: 'POST', confirmToken });
}

/* ----------------------------------------------------- account security -- */

export interface TwoFactorSetup {
  secret: string;
  otpauthUrl: string;
}

export function setupTwoFactor(password: string): Promise<TwoFactorSetup> {
  return request('/user/2fa/setup', { method: 'POST', body: { password } });
}

export function enableTwoFactor(code: string): Promise<{ recoveryCodes: string[] }> {
  return request('/user/2fa/enable', { method: 'POST', body: { code } });
}

export function disableTwoFactor(password: string): Promise<{ success: boolean }> {
  return request('/user/2fa/disable', { method: 'POST', body: { password } });
}

export interface SessionItem {
  id: string;
  createdAt: string;
  expiresAt: string;
  userAgent: string | null;
  ip: string | null;
  current: boolean;
}

export function listSessions(signal?: AbortSignal): Promise<SessionItem[]> {
  return request('/user/sessions', { signal });
}

export function revokeSession(id: string): Promise<{ success: boolean; current: boolean }> {
  return request(`/user/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export function revokeOtherSessions(): Promise<{ success: boolean; revoked: number }> {
  return request('/user/sessions/revoke-others', { method: 'POST' });
}

/* ------------------------------------------------------ email and account -- */

/** Set or clear the account email after a fresh identity check. Returns the updated user. */
export function updateEmail(email: string, confirmToken: string): Promise<User> {
  return request('/user/email', { method: 'PUT', body: { email }, confirmToken });
}

export function resendVerification(): Promise<{ success: boolean }> {
  return request('/user/email/resend', { method: 'POST' });
}

export function deleteAccount(confirmToken: string): Promise<{ success: boolean }> {
  return request('/user', {
    method: 'DELETE',
    body: { confirm: 'DELETE' },
    confirmToken,
  });
}

/* ----------------------------------------------------------------- stats -- */

export function getStats(signal?: AbortSignal): Promise<UserStats> {
  return request('/user/stats', { signal });
}

/* ----------------------------------------------------------------- files -- */

export interface FileQuery {
  q?: string;
  folder?: string;
  tag?: string;
  type?: string;
  sort?: string;
  page?: number;
  limit?: number;
}

export function listFiles(query: FileQuery, signal?: AbortSignal): Promise<FileList> {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== null && value !== '') params.set(key, String(value));
  }
  const suffix = params.toString();
  return request(`/user/files${suffix ? `?${suffix}` : ''}`, { signal });
}

export function getFile(id: string): Promise<FileItem> {
  return request(`/user/files/${encodeURIComponent(id)}`);
}

export interface FileUpdate {
  originalName?: string;
  folderId?: string;
  clearFolder?: boolean;
  expiresIn?: string;
  clearExpiry?: boolean;
  password?: string;
  clearPassword?: boolean;
  maxViews?: number;
  clearMaxViews?: boolean;
  tagIds?: string[];
}

export function updateFile(id: string, body: FileUpdate): Promise<FileItem> {
  return request(`/user/files/${encodeURIComponent(id)}`, { method: 'PATCH', body });
}

export function deleteFile(id: string): Promise<{ success: boolean }> {
  return request(`/user/files/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export interface UploadOptions {
  folder?: string;
  expiresIn?: string;
  password?: string;
  maxViews?: number;
  format?: string;
  tagIds?: string[];
}

/** POST one multipart form with upload progress, abort support, and the shared error shape. */
function postForm<T>(
  url: string,
  form: FormData,
  onProgress?: (percent: number) => void,
  signal?: AbortSignal,
  headers?: Record<string, string>,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', url);
    xhr.withCredentials = true;
    if (headers) {
      for (const [name, value] of Object.entries(headers)) xhr.setRequestHeader(name, value);
    }
    if (onProgress) {
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable) onProgress(Math.round((event.loaded / event.total) * 100));
      };
    }
    xhr.onerror = () => reject(new ApiError('Could not reach the server. Check your connection and try again.', 0));
    xhr.onabort = () => reject(new ApiError('Upload cancelled.', 0));
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          const data = JSON.parse(xhr.responseText) as T;
          onProgress?.(100);
          resolve(data);
        } catch {
          reject(new ApiError('The server sent an unexpected answer. Try again.', xhr.status));
        }
        return;
      }
      const error = readError(xhr.status, xhr.responseText, xhr.getResponseHeader('Retry-After'));
      if (xhr.status === 401) window.dispatchEvent(new Event('swoopd:unauthorized'));
      reject(error);
    };
    if (signal) {
      if (signal.aborted) {
        reject(new ApiError('Upload cancelled.', 0));
        return;
      }
      signal.addEventListener('abort', () => xhr.abort(), { once: true });
    }
    xhr.send(form);
  });
}

export function uploadFiles(
  files: File[],
  options: UploadOptions,
  onProgress?: (percent: number) => void,
  signal?: AbortSignal,
): Promise<UploadResponse> {
  const form = new FormData();
  for (const file of files) form.append('file', file, file.name);
  if (options.folder) form.append('folder', options.folder);
  if (options.expiresIn) form.append('expiresIn', options.expiresIn);
  if (options.password) form.append('password', options.password);
  if (options.maxViews) form.append('maxViews', String(options.maxViews));
  if (options.format) form.append('format', options.format);
  if (options.tagIds && options.tagIds.length) form.append('tagIds', options.tagIds.join(','));
  return postForm<UploadResponse>('/api/upload', form, onProgress, signal);
}

/* --------------------------------------------------------------- folders -- */

export function listFolders(signal?: AbortSignal): Promise<Folder[]> {
  return request('/user/folders', { signal });
}

export function createFolder(body: { name: string; color?: string }): Promise<Folder> {
  return request('/user/folders', { method: 'POST', body });
}

export function updateFolder(id: string, body: { name?: string; color?: string }): Promise<Folder> {
  return request(`/user/folders/${encodeURIComponent(id)}`, { method: 'PATCH', body });
}

export function deleteFolder(id: string): Promise<{ success: boolean }> {
  return request(`/user/folders/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/* ---------------------------------------------------------------- links -- */

export function listUrls(signal?: AbortSignal): Promise<UrlItem[]> {
  return request('/user/urls', { signal });
}

export interface UrlCreate {
  destination: string;
  vanity?: string;
  password?: string;
  maxViews?: number;
  expiresIn?: string;
}

export function createUrl(body: UrlCreate): Promise<UrlItem> {
  return request('/user/urls', { method: 'POST', body });
}

export interface UrlUpdate {
  destination?: string;
  vanity?: string;
  enabled?: boolean;
  password?: string;
  clearPassword?: boolean;
  maxViews?: number;
  clearMaxViews?: boolean;
  expiresIn?: string;
  clearExpiry?: boolean;
}

export function updateUrl(id: string, body: UrlUpdate): Promise<UrlItem> {
  return request(`/user/urls/${encodeURIComponent(id)}`, { method: 'PATCH', body });
}

export function deleteUrl(id: string): Promise<{ success: boolean }> {
  return request(`/user/urls/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/* ----------------------------------------------------------------- tags -- */

export function listTags(signal?: AbortSignal): Promise<Tag[]> {
  return request('/user/tags', { signal });
}

export function createTag(body: { name: string; color?: string }): Promise<Tag> {
  return request('/user/tags', { method: 'POST', body });
}

export function updateTag(id: string, body: { name?: string; color?: string }): Promise<Tag> {
  return request(`/user/tags/${encodeURIComponent(id)}`, { method: 'PATCH', body });
}

export function deleteTag(id: string): Promise<{ success: boolean }> {
  return request(`/user/tags/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/* ---------------------------------------------------------------- admin -- */

export function getServerSettings(): Promise<ServerSettings> {
  return request('/server/settings');
}

export function updateServerSettings(body: {
  instanceName?: string;
  registrationEnabled?: boolean;
  defaultQuotaBytes?: number;
  clearDefaultQuota?: boolean;
  requireAdmin2fa?: boolean;
  operatorName?: string;
  contactEmail?: string;
  termsText?: string;
  privacyText?: string;
}): Promise<ServerSettings> {
  return request('/server/settings', { method: 'PATCH', body });
}

export interface InviteItem {
  id: string;
  code: string;
  maxUses: number | null;
  uses: number;
  expiresAt: string | null;
  createdAt: string;
  active: boolean;
}

export function listInvites(signal?: AbortSignal): Promise<InviteItem[]> {
  return request('/invites', { signal });
}

export function createInvite(body: { maxUses?: number; expiresIn?: string }): Promise<InviteItem> {
  return request('/invites', { method: 'POST', body });
}

export function deleteInvite(id: string): Promise<{ success: boolean }> {
  return request(`/invites/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export function listUsers(signal?: AbortSignal): Promise<User[]> {
  return request('/users', { signal });
}

export interface UserCreate {
  username: string;
  password: string;
  role?: Role;
  quotaBytes?: number;
}

export function createUser(body: UserCreate): Promise<User> {
  return request('/users', { method: 'POST', body });
}

export interface UserUpdate {
  role?: Role;
  quotaBytes?: number;
  clearQuota?: boolean;
  password?: string;
  disable2fa?: boolean;
}

export function updateUser(id: string, body: UserUpdate, confirmToken?: string): Promise<User> {
  return request(`/users/${encodeURIComponent(id)}`, { method: 'PATCH', body, confirmToken });
}

export function deleteUser(id: string): Promise<{ success: boolean }> {
  return request(`/users/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/* --------------------------------------------------------------- system -- */
export interface SystemInfo {
  version: string;
  uptimeSeconds: number;
  dataDir: string;
  dbBytes: number;
  uploadsBytes: number;
  thumbsBytes: number;
  filesCount: number;
  usersCount: number;
  urlsCount: number;
  foldersCount: number;
  bioPagesCount: number;
  bioDomainsCount: number;
  eventsCount: number;
  maxUploadMb: number;
  filesLength: number;
  cleanupIntervalSecs: number;
  publicUrl: string | null;
  frontendBuilt: boolean;
  instanceName: string;
  registrationEnabled: boolean;
  inviteRegistrationEnabled: boolean;
}

export interface ServerEvent {
  id: string;
  username: string | null;
  action: string;
  summary: string;
  createdAt: string;
}

export function getSystemInfo(signal?: AbortSignal): Promise<SystemInfo> {
  return request('/server/system', { signal });
}

export function listEvents(limit = 50, signal?: AbortSignal): Promise<ServerEvent[]> {
  return request(`/server/events?limit=${limit}`, { signal });
}

export interface BackupImportResult {
  success: boolean;
  users: number;
  files: number;
  folders: number;
  urls: number;
  bioPages: number;
  signedOut: boolean;
}

/** Download a confirmed archive as a Blob. Throws ApiError on failure. */
async function downloadConfirmedArchive(
  path: string,
  confirmToken: string,
  fallbackName: string,
): Promise<{ blob: Blob; filename: string }> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      credentials: 'same-origin',
      headers: { 'X-Swoopd-Confirm': confirmToken },
    });
  } catch {
    throw new ApiError('Could not reach the server. Check your connection and try again.', 0);
  }
  if (!response.ok) {
    const text = await response.text();
    const error = readError(response.status, text, response.headers.get('Retry-After'));
    if (response.status === 401) window.dispatchEvent(new Event('swoopd:unauthorized'));
    throw error;
  }
  const disposition = response.headers.get('Content-Disposition') ?? '';
  const match = /filename="([^"]+)"/.exec(disposition);
  const filename = match ? match[1] : fallbackName;
  return { blob: await response.blob(), filename };
}

/** Download the server backup archive as a Blob. Throws ApiError on failure. */
export function downloadBackup(confirmToken: string): Promise<{ blob: Blob; filename: string }> {
  return downloadConfirmedArchive('/server/backup/export', confirmToken, 'swoopd-backup.tar');
}

/** Download everything in your own account as a .tar archive. */
export function exportAccount(confirmToken: string): Promise<{ blob: Blob; filename: string }> {
  return downloadConfirmedArchive('/user/export', confirmToken, 'swoopd-account.tar');
}

export function importBackup(
  file: File,
  confirmToken: string,
  onProgress?: (percent: number) => void,
): Promise<BackupImportResult> {
  const form = new FormData();
  form.append('file', file, file.name);
  return postForm<BackupImportResult>('/api/server/backup/import', form, onProgress, undefined, {
    'X-Swoopd-Confirm': confirmToken,
  });
}

/* ----------------------------------------------------------------- files -- */
export type BulkAction = 'delete' | 'folder' | 'tag' | 'untag';

export function bulkFiles(body: {
  ids: string[];
  action: BulkAction;
  folderId?: string | null;
  tagIds?: string[];
}): Promise<{ success: boolean; affected: number }> {
  return request('/user/files/bulk', { method: 'POST', body });
}

/* ------------------------------------------------------------------- bio -- */
export interface BioLinkPublic {
  id: string;
  kind: 'link' | 'social' | string;
  title: string;
  subtitle: string;
  icon: string;
  href: string;
}

export interface BioPublic {
  slug: string;
  displayName: string;
  bio: string;
  avatarUrl: string | null;
  badges: string[];
  typingText: string;
  bgType: 'color' | 'gradient' | 'image' | string;
  bgColor: string;
  bgGradient: string;
  bgImageUrl: string | null;
  accentColor: string;
  textColor: string;
  buttonStyle: 'solid' | 'outline' | 'glass' | string;
  font: 'display' | 'sans' | 'mono' | string;
  effect: 'none' | 'embers' | 'aurora' | 'grid' | 'rain' | string;
  footerText: string;
  views: number;
  links: BioLinkPublic[];
}

export interface BioLinkEditor {
  id: string;
  kind: 'link' | 'social';
  title: string;
  subtitle: string;
  url: string;
  icon: string;
  enabled: boolean;
  clicks: number;
  href: string;
}

export interface BioDomain {
  id: string;
  hostname: string;
  verificationToken: string;
  verified: boolean;
  verifiedAt: string | null;
  createdAt: string;
  lastSeenAt: string | null;
}

export interface BioEditor {
  slug: string;
  displayName: string;
  bio: string;
  avatarUrl: string | null;
  badges: string[];
  typingText: string;
  bgType: 'color' | 'gradient' | 'image';
  bgColor: string;
  bgGradient: string;
  bgImageUrl: string | null;
  accentColor: string;
  textColor: string;
  buttonStyle: 'solid' | 'outline' | 'glass';
  font: 'display' | 'sans' | 'mono';
  effect: 'none' | 'embers' | 'aurora' | 'grid' | 'rain';
  footerText: string;
  views: number;
  createdAt: string;
  links: BioLinkEditor[];
  domains: BioDomain[];
  path: string;
  baseUrl: string;
  domainLimit: number;
}

export interface BioUpdate {
  slug?: string;
  displayName?: string;
  bio?: string;
  badges?: string[];
  typingText?: string;
  bgType?: string;
  bgColor?: string;
  bgGradient?: string;
  accentColor?: string;
  textColor?: string;
  buttonStyle?: string;
  font?: string;
  effect?: string;
  footerText?: string;
  clearAvatar?: boolean;
  clearBackground?: boolean;
}

export interface BioLinkInput {
  id?: string;
  kind: 'link' | 'social';
  title?: string;
  subtitle?: string;
  url: string;
  icon?: string;
  enabled?: boolean;
}

export function getBio(signal?: AbortSignal): Promise<BioEditor> {
  return request('/user/bio', { signal });
}

export function updateBio(body: BioUpdate): Promise<BioEditor> {
  return request('/user/bio', { method: 'PATCH', body });
}

export function saveBioLinks(links: BioLinkInput[]): Promise<BioEditor> {
  return request('/user/bio/links', { method: 'PUT', body: { links } });
}

export function uploadBioImage(kind: 'avatar' | 'background', file: File): Promise<BioEditor> {
  const form = new FormData();
  form.append('file', file, file.name);
  return postForm<BioEditor>(`/api/user/bio/${kind}`, form);
}

export function addBioDomain(hostname: string): Promise<BioEditor> {
  return request('/user/bio/domains', { method: 'POST', body: { hostname } });
}

export function deleteBioDomain(id: string): Promise<BioEditor> {
  return request(`/user/bio/domains/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/** Check the domain's DNS TXT record and mark it verified on success. */
export function verifyBioDomain(id: string): Promise<BioEditor> {
  return request(`/user/bio/domains/${encodeURIComponent(id)}/verify`, { method: 'POST' });
}

export function getPublicBio(slug: string, signal?: AbortSignal): Promise<BioPublic> {
  return request(`/bio/${encodeURIComponent(slug)}`, { signal });
}

/** Ask the server if the current hostname is a connected bio domain. */
export function resolveBioDomain(signal?: AbortSignal): Promise<BioPublic> {
  return request('/bio/resolve', { signal });
}
