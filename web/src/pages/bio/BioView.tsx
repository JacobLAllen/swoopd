import { useEffect, useState, type CSSProperties } from 'react';
import {
  AtSign,
  ArrowUpRight,
  Camera,
  Code2,
  Coffee,
  Dribbble,
  Gamepad2,
  Github,
  Globe,
  Heart,
  Instagram,
  Link as LinkIcon,
  Linkedin,
  Mail,
  MessageCircle,
  Music,
  Palette,
  Star,
  Twitch,
  Youtube,
} from 'lucide-react';
import type { BioLinkPublic, BioPublic } from '../../api';
import { usePrefersReducedMotion } from '../../lib/motion';

/* ----------------------------------------------------------- palette -- */

export interface BioGradient {
  id: string;
  label: string;
  css: string;
  swatch: string;
}

export const BIO_GRADIENTS: BioGradient[] = [
  {
    id: 'ember',
    label: 'Ember',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(255, 106, 53, 0.4), transparent 62%), linear-gradient(165deg, #2b1409 0%, #170c08 46%, #0b0c0f 100%)',
    swatch: 'linear-gradient(140deg, #ff8a4c, #2b1409)',
  },
  {
    id: 'dusk',
    label: 'Dusk',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(160, 100, 255, 0.36), transparent 62%), linear-gradient(165deg, #2a1846 0%, #170d28 48%, #0b0a12 100%)',
    swatch: 'linear-gradient(140deg, #b58cff, #241338)',
  },
  {
    id: 'ocean',
    label: 'Ocean',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(56, 189, 248, 0.32), transparent 62%), linear-gradient(165deg, #0a2a3c 0%, #071a28 48%, #060c14 100%)',
    swatch: 'linear-gradient(140deg, #56c8f5, #0a2a3c)',
  },
  {
    id: 'forest',
    label: 'Forest',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(74, 222, 128, 0.26), transparent 62%), linear-gradient(165deg, #10291b 0%, #0a1a12 48%, #070d0a 100%)',
    swatch: 'linear-gradient(140deg, #6ee79a, #10291b)',
  },
  {
    id: 'berry',
    label: 'Berry',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(244, 114, 182, 0.32), transparent 62%), linear-gradient(165deg, #35122b 0%, #1f0b1a 48%, #0e070c 100%)',
    swatch: 'linear-gradient(140deg, #f78bc8, #35122b)',
  },
  {
    id: 'mono',
    label: 'Mono',
    css: 'radial-gradient(120% 90% at 50% 0%, rgba(244, 240, 231, 0.12), transparent 62%), linear-gradient(165deg, #24262c 0%, #15171c 48%, #0b0c0f 100%)',
    swatch: 'linear-gradient(140deg, #d9d5cb, #24262c)',
  },
];

export const BIO_EFFECTS: { id: string; label: string }[] = [
  { id: 'embers', label: 'Embers' },
  { id: 'aurora', label: 'Aurora' },
  { id: 'grid', label: 'Grid' },
  { id: 'rain', label: 'Rain' },
  { id: 'none', label: 'None' },
];

export const BIO_FONTS: { id: string; label: string }[] = [
  { id: 'display', label: 'Syne' },
  { id: 'sans', label: 'DM Sans' },
  { id: 'mono', label: 'JetBrains Mono' },
];

export const BIO_BUTTON_STYLES: { id: string; label: string }[] = [
  { id: 'solid', label: 'Solid' },
  { id: 'outline', label: 'Outline' },
  { id: 'glass', label: 'Glass' },
];

export const BIO_ICONS: { id: string; label: string }[] = [
  { id: 'link', label: 'Link' },
  { id: 'github', label: 'GitHub' },
  { id: 'x', label: 'X' },
  { id: 'instagram', label: 'Instagram' },
  { id: 'youtube', label: 'YouTube' },
  { id: 'twitch', label: 'Twitch' },
  { id: 'tiktok', label: 'TikTok' },
  { id: 'discord', label: 'Discord' },
  { id: 'telegram', label: 'Telegram' },
  { id: 'spotify', label: 'Spotify' },
  { id: 'linkedin', label: 'LinkedIn' },
  { id: 'reddit', label: 'Reddit' },
  { id: 'mastodon', label: 'Mastodon' },
  { id: 'dribbble', label: 'Dribbble' },
  { id: 'behance', label: 'Behance' },
  { id: 'steam', label: 'Steam' },
  { id: 'globe', label: 'Website' },
  { id: 'mail', label: 'Email' },
  { id: 'music', label: 'Music' },
  { id: 'camera', label: 'Camera' },
  { id: 'heart', label: 'Heart' },
  { id: 'star', label: 'Star' },
  { id: 'gamepad', label: 'Games' },
  { id: 'code', label: 'Code' },
  { id: 'palette', label: 'Design' },
  { id: 'coffee', label: 'Coffee' },
];

export function gradientCss(id: string): string {
  return BIO_GRADIENTS.find((item) => item.id === id)?.css ?? BIO_GRADIENTS[0].css;
}

export function bioFontFamily(font: string): string {
  if (font === 'sans') return 'var(--font-body)';
  if (font === 'mono') return 'var(--font-mono)';
  return 'var(--font-display)';
}

export function iconLabel(icon: string): string {
  return BIO_ICONS.find((item) => item.id === icon)?.label ?? 'Link';
}

export function hexToRgb(hex: string): [number, number, number] {
  const clean = /^#[0-9a-fA-F]{6}$/.test(hex) ? hex.slice(1) : 'ff6a35';
  return [
    parseInt(clean.slice(0, 2), 16),
    parseInt(clean.slice(2, 4), 16),
    parseInt(clean.slice(4, 6), 16),
  ];
}

export function alpha(hex: string, value: number): string {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${value})`;
}

/** Pick a dark or light ink for text placed on the given background color. */
export function readableInk(hex: string): string {
  const [r, g, b] = hexToRgb(hex).map((value) => {
    const channel = value / 255;
    return channel <= 0.03928 ? channel / 12.92 : Math.pow((channel + 0.055) / 1.055, 2.4);
  }) as [number, number, number];
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const withDark = (luminance + 0.05) / 0.05;
  const withWhite = 1.05 / (luminance + 0.05);
  return withDark >= withWhite ? '#120b07' : '#ffffff';
}

/* ------------------------------------------------------------- icons -- */

function BrandSvg({ path, size, viewBox = '0 0 24 24' }: { path: string; size: number; viewBox?: string }) {
  return (
    <svg width={size} height={size} viewBox={viewBox} fill="currentColor" aria-hidden="true" focusable="false">
      <path d={path} />
    </svg>
  );
}

const BRAND_PATHS: Record<string, string> = {
  x: 'M18.9 2H22l-7.1 8.1L23.3 22h-6.6l-5.2-6.8L5.6 22H2.5l7.6-8.7L1 2h6.8l4.7 6.2L18.9 2Z',
  tiktok:
    'M12.525.02c1.31-.02 2.61-.01 3.91-.02.08 1.53.63 3.09 1.75 4.17 1.12 1.11 2.7 1.62 4.24 1.79v4.03c-1.44-.05-2.89-.35-4.2-.97-.57-.26-1.1-.59-1.62-.93-.01 2.92.01 5.84-.02 8.75-.08 1.4-.54 2.79-1.35 3.94-1.31 1.92-3.58 3.17-5.91 3.21-1.43.08-2.86-.31-4.08-1.03-2.02-1.19-3.44-3.37-3.65-5.71-.02-.5-.03-1-.01-1.49.18-1.9 1.12-3.72 2.58-4.96 1.66-1.44 3.98-2.13 6.15-1.72.02 1.48-.04 2.96-.04 4.44-.99-.32-2.15-.23-3.02.37-.63.41-1.11 1.04-1.36 1.75-.21.51-.15 1.07-.14 1.61.24 1.64 1.82 3.02 3.5 2.87 1.12-.01 2.19-.66 2.77-1.61.19-.33.4-.67.41-1.06.1-1.79.06-3.57.07-5.36.01-4.03-.01-8.05.02-12.07Z',
  discord:
    'M20.317 4.37a19.79 19.79 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.865-.608 1.25-1.845-.277-3.68-.277-5.487 0-.163-.393-.406-.875-.617-1.25a.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.1 18.058a.082.082 0 0 0 .031.056 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.873-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128c.126-.094.252-.192.372-.291a.074.074 0 0 1 .077-.011c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.099.246.198.373.292a.077.077 0 0 1-.006.127 12.3 12.3 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.84 19.84 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.03zM8.02 15.33c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.956 2.418-2.157 2.418zm7.975 0c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.946 2.418-2.157 2.418Z',
  telegram:
    'M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z',
  spotify:
    'M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02zm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2zm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z',
};

export function BioIcon({ name, size = 20 }: { name: string; size?: number }) {
  const brand = BRAND_PATHS[name];
  if (brand) return <BrandSvg path={brand} size={size} />;
  const common = { size, 'aria-hidden': true as const };
  switch (name) {
    case 'github':
      return <Github {...common} />;
    case 'instagram':
      return <Instagram {...common} />;
    case 'youtube':
      return <Youtube {...common} />;
    case 'twitch':
      return <Twitch {...common} />;
    case 'linkedin':
      return <Linkedin {...common} />;
    case 'dribbble':
      return <Dribbble {...common} />;
    case 'reddit':
      return <MessageCircle {...common} />;
    case 'mastodon':
      return <AtSign {...common} />;
    case 'behance':
      return <Palette {...common} />;
    case 'steam':
      return <Gamepad2 {...common} />;
    case 'globe':
      return <Globe {...common} />;
    case 'mail':
      return <Mail {...common} />;
    case 'music':
      return <Music {...common} />;
    case 'camera':
      return <Camera {...common} />;
    case 'heart':
      return <Heart {...common} />;
    case 'star':
      return <Star {...common} />;
    case 'gamepad':
      return <Gamepad2 {...common} />;
    case 'code':
      return <Code2 {...common} />;
    case 'palette':
      return <Palette {...common} />;
    case 'coffee':
      return <Coffee {...common} />;
    default:
      return <LinkIcon {...common} />;
  }
}

/* ------------------------------------------------------------ effects -- */

function BioEffect({ effect, accent }: { effect: string; accent: string }) {
  if (effect === 'embers') {
    return (
      <div className="bio-fx bio-fx-embers" aria-hidden="true">
        {Array.from({ length: 14 }, (_, index) => (
          <span
            key={index}
            style={{
              left: `${(index * 7.3 + 4) % 100}%`,
              animationDelay: `${(index % 7) * 0.9}s`,
              animationDuration: `${6 + (index % 5) * 1.4}s`,
              background: alpha(accent, 0.8),
              boxShadow: `0 0 10px 2px ${alpha(accent, 0.45)}`,
            }}
          />
        ))}
      </div>
    );
  }
  if (effect === 'aurora') {
    return (
      <div className="bio-fx bio-fx-aurora" aria-hidden="true">
        <span style={{ background: alpha(accent, 0.5) }} />
        <span style={{ background: 'rgba(110, 130, 255, 0.34)' }} />
        <span style={{ background: alpha(accent, 0.28) }} />
      </div>
    );
  }
  if (effect === 'grid') {
    return <div className="bio-fx bio-fx-grid" aria-hidden="true" style={{ color: alpha(accent, 0.4) }} />;
  }
  if (effect === 'rain') {
    return (
      <div className="bio-fx bio-fx-rain" aria-hidden="true">
        {Array.from({ length: 20 }, (_, index) => (
          <span
            key={index}
            style={{
              left: `${(index * 5.7 + 2) % 100}%`,
              animationDelay: `${-(index % 9) * 0.35}s`,
              animationDuration: `${0.9 + (index % 4) * 0.25}s`,
              background: `linear-gradient(to bottom, transparent, ${alpha(accent, 0.55)})`,
            }}
          />
        ))}
      </div>
    );
  }
  return null;
}

/* ------------------------------------------------------------- typing -- */

function TypingText({ text }: { text: string }) {
  const reduced = usePrefersReducedMotion();
  const [count, setCount] = useState(reduced ? text.length : 0);

  useEffect(() => {
    if (reduced) {
      setCount(text.length);
      return;
    }
    setCount(0);
    let index = 0;
    let deleting = false;
    let timer = 0;
    const tick = () => {
      if (!deleting) {
        index += 1;
        if (index >= text.length) {
          setCount(index);
          deleting = true;
          timer = window.setTimeout(tick, 2800);
          return;
        }
      } else {
        index -= 1;
        if (index <= 0) {
          index = 0;
          deleting = false;
        }
      }
      setCount(index);
      timer = window.setTimeout(tick, deleting ? 26 : 58);
    };
    timer = window.setTimeout(tick, 500);
    return () => window.clearTimeout(timer);
  }, [text, reduced]);

  return (
    <p className="bio-typing" aria-label={text}>
      <span aria-hidden="true">{text.slice(0, count)}</span>
      <i className="bio-caret" aria-hidden="true" />
    </p>
  );
}

/* ---------------------------------------------------------- link rows -- */

function LinkBody({ link }: { link: BioLinkPublic }) {
  return (
    <>
      <span className="bio-link-icon">
        <BioIcon name={link.icon} size={18} />
      </span>
      <span className="bio-link-text">
        <strong>{link.title}</strong>
        {link.subtitle && <span>{link.subtitle}</span>}
      </span>
      <ArrowUpRight className="bio-link-arrow" size={17} aria-hidden="true" />
    </>
  );
}

/* ------------------------------------------------------------ the view -- */

export interface BioViewProps {
  data: BioPublic;
  interactive?: boolean;
}

export function BioView({ data, interactive = true }: BioViewProps) {
  const name = data.displayName || `@${data.slug}`;
  const socials = data.links.filter((link) => link.kind === 'social');
  const links = data.links.filter((link) => link.kind !== 'social');

  const style = {
    '--bio-accent': data.accentColor,
    '--bio-ink': data.textColor,
    '--bio-accent-ink': readableInk(data.accentColor),
    fontFamily: bioFontFamily(data.font),
  } as CSSProperties;

  const background: CSSProperties =
    data.bgType === 'color'
      ? { background: data.bgColor }
      : data.bgType === 'image' && data.bgImageUrl
        ? {
            backgroundImage: `linear-gradient(rgba(6, 7, 9, 0.46), rgba(6, 7, 9, 0.74)), url("${data.bgImageUrl}")`,
            backgroundSize: 'cover',
            backgroundPosition: 'center',
          }
        : { background: gradientCss(data.bgGradient) };

  return (
    <div className="bio-view" style={style} data-font={data.font} data-btn={data.buttonStyle}>
      <div className="bio-bg" style={background} aria-hidden="true" />
      {data.effect !== 'none' && <BioEffect effect={data.effect} accent={data.accentColor} />}
      <div className="bio-content">
        <header className="bio-head">
          <div className="bio-avatar">
            {data.avatarUrl ? (
              <img src={data.avatarUrl} alt="" />
            ) : (
              <span aria-hidden="true">{name.replace(/^@/, '').slice(0, 1).toUpperCase() || '?'}</span>
            )}
          </div>
          <h1 className="bio-name">{name}</h1>
          {data.typingText && <TypingText text={data.typingText} />}
          {data.badges.length > 0 && (
            <ul className="bio-badges" aria-label="Badges">
              {data.badges.map((badge, index) => (
                <li key={`${badge}-${index}`}>{badge}</li>
              ))}
            </ul>
          )}
          {data.bio && <p className="bio-text">{data.bio}</p>}
        </header>

        {socials.length > 0 && (
          <ul className="bio-socials" aria-label="Social links">
            {socials.map((link) => {
              const label = link.title || iconLabel(link.icon);
              return (
                <li key={link.id}>
                  {interactive ? (
                    <a className="bio-social" href={link.href} aria-label={label} title={label}>
                      <BioIcon name={link.icon} size={20} />
                    </a>
                  ) : (
                    <span className="bio-social" title={label}>
                      <BioIcon name={link.icon} size={20} />
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        )}

        {links.length > 0 && (
          <ul className="bio-links">
            {links.map((link) => (
              <li key={link.id}>
                {interactive ? (
                  <a className="bio-link" href={link.href}>
                    <LinkBody link={link} />
                  </a>
                ) : (
                  <div className="bio-link">
                    <LinkBody link={link} />
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}

        {links.length === 0 && socials.length === 0 && (
          <p className="bio-empty">No links yet. Check back soon.</p>
        )}

        <footer className="bio-foot">
          {data.footerText && <p className="bio-footer-text">{data.footerText}</p>}
          <p className="bio-built">
            Made with <strong>Swoopd</strong>
            {data.views > 0 && (
              <>
                {' '}· {data.views.toLocaleString('en-US')} {data.views === 1 ? 'view' : 'views'}
              </>
            )}
          </p>
        </footer>
      </div>
    </div>
  );
}

