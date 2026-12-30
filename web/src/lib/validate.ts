const USERNAME_RE = /^[A-Za-z0-9_.-]{3,32}$/;

export function validateUsername(value: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) return 'Enter a username.';
  if (!USERNAME_RE.test(trimmed)) {
    return 'Use 3–32 letters, numbers, dots, dashes, or underscores.';
  }
  return null;
}

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/;

export function validateEmail(value: string, required = false): string | null {
  const trimmed = value.trim();
  if (!trimmed) return required ? 'Enter your email address.' : null;
  if (trimmed.length > 254 || !EMAIL_RE.test(trimmed)) {
    return 'Enter a valid email address, like you@example.com.';
  }
  return null;
}

export function validatePassword(value: string): string | null {
  if (!value) return 'Enter a password.';
  if (value.length < 10) return 'Use at least 10 characters.';
  if (value.length > 200) return 'Use 200 characters or fewer.';
  return null;
}

export function validateDestination(value: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) return 'Enter a destination URL.';
  if (trimmed.length > 2048) return 'The URL is too long.';
  try {
    const url = new URL(trimmed);
    if ((url.protocol !== 'http:' && url.protocol !== 'https:') || !url.hostname) {
      return 'Use a full URL that starts with http:// or https://.';
    }
  } catch {
    return 'Use a full URL that starts with http:// or https://.';
  }
  return null;
}

export function validateHexColor(value: string): string | null {
  return /^#[0-9a-fA-F]{6}$/.test(value.trim()) ? null : 'Use a six-digit hex color like #6366f1.';
}
