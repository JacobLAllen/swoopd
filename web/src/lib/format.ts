const SIZE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

/** Format a byte count with binary steps, e.g. 1536 -> "1.5 KB". */
export function formatBytes(bytes: number | null | undefined, digits = 1): string {
  if (bytes === null || bytes === undefined || Number.isNaN(bytes)) return '—';
  const value = Math.max(0, bytes);
  if (value < 1024) return `${Math.round(value)} B`;
  let size = value;
  let unit = 0;
  while (size >= 1024 && unit < SIZE_UNITS.length - 1) {
    size /= 1024;
    unit += 1;
  }
  const rounded = size >= 100 ? size.toFixed(0) : size.toFixed(digits);
  return `${rounded.replace(/\.0$/, '')} ${SIZE_UNITS[unit]}`;
}

const numberFormat = new Intl.NumberFormat();

export function formatNumber(value: number | null | undefined): string {
  if (value === null || value === undefined) return '—';
  return numberFormat.format(value);
}

export function parseDate(iso: string | null | undefined): Date | null {
  if (!iso) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? null : date;
}

export function formatDate(iso: string | null | undefined): string {
  const date = parseDate(iso);
  if (!date) return '—';
  return date.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
}

export function formatDateTime(iso: string | null | undefined): string {
  const date = parseDate(iso);
  if (!date) return '—';
  return date.toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  });
}

export function timeAgo(iso: string | null | undefined): string {
  const date = parseDate(iso);
  if (!date) return '—';
  const seconds = Math.round((Date.now() - date.getTime()) / 1000);
  if (seconds < 45) return 'just now';
  if (seconds < 3600) {
    const minutes = Math.round(seconds / 60);
    return `${minutes} min ago`;
  }
  if (seconds < 86_400) {
    const hours = Math.round(seconds / 3600);
    return `${hours} h ago`;
  }
  if (seconds < 86_400 * 14) {
    const days = Math.round(seconds / 86_400);
    return `${days} d ago`;
  }
  return formatDate(iso);
}

/** Human label for an expiry date. Past dates read "Expired". */
export function expiryLabel(iso: string | null | undefined): string {
  if (!iso) return 'Never';
  const date = parseDate(iso);
  if (!date) return 'Never';
  const diff = date.getTime() - Date.now();
  if (diff <= 0) return 'Expired';
  const hours = Math.round(diff / 3_600_000);
  const days = Math.round(diff / 86_400_000);
  if (diff < 3_600_000) return `in ${Math.max(1, Math.round(diff / 60_000))} min`;
  if (diff < 86_400_000) return `in ${hours} hour${hours === 1 ? '' : 's'}`;
  if (days < 14) return `in ${days} day${days === 1 ? '' : 's'}`;
  return formatDate(iso);
}

export type FileKind = 'image' | 'video' | 'audio' | 'document' | 'archive' | 'other';

/** Fold a MIME type into one of the buckets the server uses. */
export function fileKind(mime: string): FileKind {
  const value = (mime || '').toLowerCase();
  if (value.startsWith('image/')) return 'image';
  if (value.startsWith('video/')) return 'video';
  if (value.startsWith('audio/')) return 'audio';
  if (
    value === 'application/pdf' ||
    value === 'application/json' ||
    value === 'application/xml' ||
    value === 'application/rtf' ||
    value.startsWith('text/') ||
    value.includes('word') ||
    value.includes('document') ||
    value.includes('spreadsheet') ||
    value.includes('presentation') ||
    value.includes('excel')
  ) {
    return 'document';
  }
  if (
    value.includes('zip') ||
    value.includes('rar') ||
    value.includes('7z') ||
    value.includes('tar') ||
    value.includes('gzip') ||
    value.includes('compressed')
  ) {
    return 'archive';
  }
  return 'other';
}

export const KIND_LABEL: Record<FileKind, string> = {
  image: 'Images',
  video: 'Video',
  audio: 'Audio',
  document: 'Documents',
  archive: 'Archives',
  other: 'Other',
};

export const KIND_COLOR: Record<FileKind, string> = {
  image: '#ff6a35',
  video: '#e3a53d',
  audio: '#6fae9f',
  document: '#d8d0bf',
  archive: '#8c9099',
  other: '#5f636d',
};

export function isPreviewableImage(mime: string): boolean {
  return fileKind(mime) === 'image';
}

/** Shorten a URL for display: drop the scheme and a trailing slash. */
export function displayUrl(url: string): string {
  return url.replace(/^https?:\/\//, '').replace(/\/$/, '');
}

/** Shorten a long destination URL to its host and a hint of the path. */
export function shortDestination(url: string): string {
  try {
    const parsed = new URL(url);
    const path = parsed.pathname === '/' ? '' : parsed.pathname;
    const tail = `${path}${parsed.search}`;
    return `${parsed.host}${tail.length > 36 ? `${tail.slice(0, 34)}…` : tail}`;
  } catch {
    return url;
  }
}

/** Parse an optional positive whole number input. Returns undefined when empty. */
export function parsePositiveInt(raw: string): number | undefined | null {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  if (!/^\d+$/.test(trimmed)) return null;
  const value = Number(trimmed);
  if (!Number.isSafeInteger(value) || value < 1) return null;
  return value;
}

/** Download a text file from the browser. */
export function downloadText(filename: string, text: string, type = 'application/json'): void {
  const blob = new Blob([text], { type });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export const EXPIRY_OPTIONS = [
  { value: 'never', label: 'Never' },
  { value: '1h', label: '1 hour' },
  { value: '1d', label: '1 day' },
  { value: '7d', label: '7 days' },
  { value: '30d', label: '30 days' },
] as const;

export const UPLOAD_FORMATS = [
  { value: 'random', label: 'Random characters' },
  { value: 'name', label: 'From the file name' },
  { value: 'date', label: 'Date and time' },
  { value: 'uuid', label: 'UUID' },
  { value: 'gfycat', label: 'Three random words' },
] as const;

export const COLOR_SWATCHES = [
  '#ff6a35',
  '#e3a53d',
  '#6fae9f',
  '#7c9cf2',
  '#c58be0',
  '#e06c8a',
  '#8c9099',
  '#363a45',
];
