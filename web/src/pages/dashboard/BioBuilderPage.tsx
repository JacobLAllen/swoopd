import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  ExternalLink,
  Globe,
  Image as ImageIcon,
  Plus,
  RotateCcw,
  Save,
  ShieldCheck,
  Trash2,
  Upload,
  UserRound,
} from 'lucide-react';
import { PageHead } from './PageHead';
import { ColorField } from './ColorField';
import { ErrorBanner, LoadingBlock, Spinner } from '../../components/Bits';
import { CopyButton } from '../../components/CopyButton';
import { BioView, BIO_EFFECTS, BIO_FONTS, BIO_BUTTON_STYLES, BIO_GRADIENTS, BIO_ICONS, iconLabel } from '../bio/BioView';
import {
  ApiError,
  addBioDomain,
  deleteBioDomain,
  getBio,
  saveBioLinks,
  updateBio,
  uploadBioImage,
  verifyBioDomain,
  type BioEditor,
  type BioLinkInput,
  type BioPublic,
} from '../../api';
import { useTitle } from '../../lib/auth';
import { useToast } from '../../lib/toast';

type BgType = 'color' | 'gradient' | 'image';
type ButtonStyle = 'solid' | 'outline' | 'glass';
type FontId = 'display' | 'sans' | 'mono';
type EffectId = 'none' | 'embers' | 'aurora' | 'grid' | 'rain';

interface FormState {
  slug: string;
  displayName: string;
  bio: string;
  badges: string;
  typingText: string;
  bgType: BgType;
  bgColor: string;
  bgGradient: string;
  accentColor: string;
  textColor: string;
  buttonStyle: ButtonStyle;
  font: FontId;
  effect: EffectId;
  footerText: string;
}

interface LinkDraft {
  key: string;
  id?: string;
  kind: 'link' | 'social';
  title: string;
  subtitle: string;
  url: string;
  icon: string;
  enabled: boolean;
  clicks: number;
}

let draftSeq = 0;
const nextKey = () => `draft-${++draftSeq}`;

function toForm(bio: BioEditor): FormState {
  return {
    slug: bio.slug,
    displayName: bio.displayName,
    bio: bio.bio,
    badges: bio.badges.join(', '),
    typingText: bio.typingText,
    bgType: bio.bgType,
    bgColor: bio.bgColor,
    bgGradient: bio.bgGradient,
    accentColor: bio.accentColor,
    textColor: bio.textColor,
    buttonStyle: bio.buttonStyle,
    font: bio.font,
    effect: bio.effect,
    footerText: bio.footerText,
  };
}

function toLinks(bio: BioEditor): LinkDraft[] {
  return bio.links.map((link) => ({
    key: link.id,
    id: link.id,
    kind: link.kind,
    title: link.title,
    subtitle: link.subtitle,
    url: link.url,
    icon: link.icon,
    enabled: link.enabled,
    clicks: link.clicks,
  }));
}

function linksFingerprint(links: LinkDraft[]): string {
  return JSON.stringify(
    links.map((link) => ({
      id: link.id ?? '',
      kind: link.kind,
      title: link.title,
      subtitle: link.subtitle,
      url: link.url,
      icon: link.icon,
      enabled: link.enabled,
    })),
  );
}

function parseBadges(raw: string): string[] {
  return raw
    .split(',')
    .map((badge) => badge.trim())
    .filter(Boolean)
    .slice(0, 6);
}

function isHex(value: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(value);
}

function formatDay(iso: string | null): string | null {
  if (!iso) return null;
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
}

const IMAGE_TYPES = 'image/png,image/jpeg,image/webp,image/gif,image/avif';

export function BioBuilderPage() {
  useTitle('Bio page');
  const { notify } = useToast();

  const [bio, setBio] = useState<BioEditor | null>(null);
  const [form, setForm] = useState<FormState | null>(null);
  const [links, setLinks] = useState<LinkDraft[]>([]);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reload, setReload] = useState(0);
  const [busy, setBusy] = useState(false);
  const [mediaBusy, setMediaBusy] = useState<string | null>(null);
  const [domainInput, setDomainInput] = useState('');
  const [domainBusy, setDomainBusy] = useState(false);
  const [verifyingId, setVerifyingId] = useState<string | null>(null);
  const avatarInput = useRef<HTMLInputElement>(null);
  const backgroundInput = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const controller = new AbortController();
    setLoadError(null);
    getBio(controller.signal)
      .then((result) => {
        setBio(result);
        setForm(toForm(result));
        setLinks(toLinks(result));
      })
      .catch((caught) => {
        if ((caught as Error).name === 'AbortError') return;
        setLoadError(caught instanceof ApiError ? caught.message : 'Could not load your bio page.');
      });
    return () => controller.abort();
  }, [reload]);

  const patchForm = useCallback(<K extends keyof FormState>(key: K, value: FormState[K]) => {
    setForm((current) => (current ? { ...current, [key]: value } : current));
  }, []);

  const formDirty = useMemo(() => {
    if (!bio || !form) return false;
    return JSON.stringify(form) !== JSON.stringify(toForm(bio));
  }, [bio, form]);

  const linksDirty = useMemo(() => {
    if (!bio) return false;
    return linksFingerprint(links) !== linksFingerprint(toLinks(bio));
  }, [bio, links]);

  const dirty = formDirty || linksDirty;

  const preview = useMemo<BioPublic | null>(() => {
    if (!bio || !form) return null;
    const slug = form.slug.trim() || bio.slug;
    const displayName = form.displayName.trim() || `@${slug}`;
    return {
      slug,
      displayName,
      bio: form.bio,
      avatarUrl: bio.avatarUrl,
      badges: parseBadges(form.badges),
      typingText: form.typingText,
      bgType: form.bgType,
      bgColor: form.bgColor,
      bgGradient: form.bgGradient,
      bgImageUrl: bio.bgImageUrl,
      accentColor: form.accentColor,
      textColor: form.textColor,
      buttonStyle: form.buttonStyle,
      font: form.font,
      effect: form.effect,
      footerText: form.footerText,
      views: bio.views,
      links: links
        .filter((link) => link.enabled && (link.url.trim() !== '' || link.title.trim() !== ''))
        .map((link) => ({
          id: link.key,
          kind: link.kind,
          title: link.title.trim() || (link.kind === 'social' ? iconLabel(link.icon) : 'Untitled link'),
          subtitle: link.subtitle.trim(),
          icon: link.icon,
          href: '#',
        })),
    };
  }, [bio, form, links]);

  const save = async () => {
    if (!bio || !form || busy) return;
    const slug = form.slug.trim().toLowerCase();
    if (!/^[a-z0-9][a-z0-9_-]{1,28}[a-z0-9]$/.test(slug)) {
      setError('Address must be 3–30 characters using lowercase letters, numbers, dashes, or underscores.');
      return;
    }
    if (!formDirty && !linksDirty) return;
    const prepared: BioLinkInput[] = [];
    if (linksDirty) {
      for (let index = 0; index < links.length; index += 1) {
        const link = links[index];
        const url = link.url.trim();
        const title = link.title.trim();
        if (!link.id && !url && !title) continue;
        if (!url) {
          setError(`Link ${index + 1} needs a URL.`);
          return;
        }
        if (!/^(https?:\/\/|mailto:)/i.test(url)) {
          setError(`Link ${index + 1} must start with http://, https://, or mailto:.`);
          return;
        }
        if (link.kind === 'link' && !title) {
          setError(`Link ${index + 1} needs a title.`);
          return;
        }
        prepared.push({
          id: link.id,
          kind: link.kind,
          title: title || undefined,
          subtitle: link.kind === 'link' ? link.subtitle.trim() || undefined : undefined,
          url,
          icon: link.icon,
          enabled: link.enabled,
        });
      }
    }
    setBusy(true);
    setError(null);
    try {
      let result = bio;
      if (formDirty) {
        result = await updateBio({
          slug,
          displayName: form.displayName,
          bio: form.bio,
          badges: parseBadges(form.badges),
          typingText: form.typingText,
          bgType: form.bgType,
          bgColor: form.bgColor,
          bgGradient: form.bgGradient,
          accentColor: form.accentColor,
          textColor: form.textColor,
          buttonStyle: form.buttonStyle,
          font: form.font,
          effect: form.effect,
          footerText: form.footerText,
        });
      }
      if (linksDirty) {
        result = await saveBioLinks(prepared);
      }
      setBio(result);
      setForm(toForm(result));
      setLinks(toLinks(result));
      notify('Bio page saved.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save the bio page. Try again.');
    } finally {
      setBusy(false);
    }
  };

  const pickImage = async (kind: 'avatar' | 'background', file: File | undefined, input: HTMLInputElement | null) => {
    if (!file || !bio) return;
    if (input) input.value = '';
    if (!/^image\/(png|jpeg|webp|gif|avif)$/.test(file.type)) {
      setError('Image must be a PNG, JPG, WebP, GIF, or AVIF file.');
      return;
    }
    if (file.size > 5 * 1024 * 1024) {
      setError('Image must be 5 MB or smaller.');
      return;
    }
    setMediaBusy(kind);
    setError(null);
    try {
      const result = await uploadBioImage(kind, file);
      setBio((current) =>
        current
          ? { ...current, avatarUrl: result.avatarUrl, bgImageUrl: result.bgImageUrl, bgType: result.bgType }
          : current,
      );
      if (kind === 'background') patchForm('bgType', 'image');
      notify(kind === 'avatar' ? 'Avatar updated.' : 'Background updated.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not upload the image. Try again.');
    } finally {
      setMediaBusy(null);
    }
  };

  const clearImage = async (kind: 'avatar' | 'background') => {
    if (!bio || mediaBusy) return;
    setMediaBusy(`${kind}-remove`);
    setError(null);
    try {
      await updateBio(kind === 'avatar' ? { clearAvatar: true } : { clearBackground: true });
      setBio((current) => {
        if (!current) return current;
        if (kind === 'avatar') return { ...current, avatarUrl: null };
        return { ...current, bgImageUrl: null };
      });
      if (kind === 'background' && form?.bgType === 'image') patchForm('bgType', 'gradient');
      notify(kind === 'avatar' ? 'Avatar removed.' : 'Background image removed.', 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not remove the image. Try again.');
    } finally {
      setMediaBusy(null);
    }
  };

  const connectDomain = async () => {
    const hostname = domainInput.trim();
    if (!hostname || domainBusy) return;
    setDomainBusy(true);
    setError(null);
    try {
      const result = await addBioDomain(hostname);
      setBio((current) => (current ? { ...current, domains: result.domains } : current));
      setDomainInput('');
      notify(`${hostname.toLowerCase()} added. Add the DNS record shown to verify it.`, 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not connect the domain. Try again.');
    } finally {
      setDomainBusy(false);
    }
  };

  const removeDomain = async (id: string, hostname: string) => {
    if (domainBusy) return;
    setDomainBusy(true);
    setError(null);
    try {
      const result = await deleteBioDomain(id);
      setBio((current) => (current ? { ...current, domains: result.domains } : current));
      notify(`${hostname} removed.`, 'ok');
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not remove the domain. Try again.');
    } finally {
      setDomainBusy(false);
    }
  };

  const verifyDomain = async (id: string, hostname: string) => {
    if (verifyingId) return;
    setVerifyingId(id);
    setError(null);
    try {
      const result = await verifyBioDomain(id);
      setBio((current) => (current ? { ...current, domains: result.domains } : current));
      notify(`${hostname} verified.`, 'ok');
    } catch (caught) {
      setError(
        caught instanceof ApiError
          ? caught.message
          : 'Could not verify the domain. Check the TXT record and try again.',
      );
    } finally {
      setVerifyingId(null);
    }
  };

  const addLink = (kind: 'link' | 'social') => {
    setLinks((list) => [
      ...list,
      {
        key: nextKey(),
        kind,
        title: '',
        subtitle: '',
        url: '',
        icon: kind === 'social' ? 'instagram' : 'link',
        enabled: true,
        clicks: 0,
      },
    ]);
  };

  const updateLink = (key: string, patch: Partial<LinkDraft>) => {
    setLinks((list) => list.map((link) => (link.key === key ? { ...link, ...patch } : link)));
  };

  const moveLink = (index: number, direction: -1 | 1) => {
    setLinks((list) => {
      const target = index + direction;
      if (target < 0 || target >= list.length) return list;
      const copy = [...list];
      [copy[index], copy[target]] = [copy[target], copy[index]];
      return copy;
    });
  };

  const removeLink = (key: string) => setLinks((list) => list.filter((link) => link.key !== key));

  const hostTarget = bio ? bio.baseUrl.replace(/^https?:\/\//, '').replace(/\/.*$/, '') : '';

  return (
    <>
      <PageHead
        title="Bio page"
        sub="One page for your links, with its own address and effects. Edit on the left; the preview follows."
      >
        {bio && (
          <a
            className="btn btn-ghost"
            href={`${bio.baseUrl}${bio.path}`}
            target="_blank"
            rel="noreferrer"
          >
            <ExternalLink size={16} aria-hidden="true" /> Open page
          </a>
        )}
        <button type="button" className="btn btn-primary" onClick={save} disabled={!bio || !dirty || busy}>
          {busy ? <Spinner size={16} /> : <Save size={16} aria-hidden="true" />}
          {busy ? 'Saving…' : 'Save changes'}
        </button>
      </PageHead>

      {error && (
        <p className="form-error bio-error" role="alert">
          {error}
        </p>
      )}

      {loadError && !bio && <ErrorBanner message={loadError} onRetry={() => setReload((value) => value + 1)} />}
      {!bio && !loadError && <LoadingBlock label="Loading your bio page…" />}

      {bio && form && preview && (
        <div className="bio-builder">
          <div className="bio-builder-edit">
            {/* ------------------------------------------------ profile */}
            <section className="panel settings-panel" aria-labelledby="bio-profile-title">
              <header className="panel-head">
                <div>
                  <h2 id="bio-profile-title">
                    <UserRound size={17} aria-hidden="true" /> Profile
                  </h2>
                  <p className="panel-sub">The name, avatar, and words at the top of your page.</p>
                </div>
              </header>
              <div className="form settings-form">
                <div className="form-row">
                  <div className="field">
                    <label htmlFor="bio-display-name">Display name</label>
                    <input
                      id="bio-display-name"
                      className="input"
                      maxLength={50}
                      placeholder={bio.slug}
                      value={form.displayName}
                      onChange={(event) => patchForm('displayName', event.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="bio-slug">Page address</label>
                    <div className="input-prefix">
                      <span aria-hidden="true">/bio/</span>
                      <input
                        id="bio-slug"
                        className="input"
                        maxLength={30}
                        autoCapitalize="none"
                        spellCheck={false}
                        value={form.slug}
                        onChange={(event) => patchForm('slug', event.target.value.toLowerCase())}
                      />
                    </div>
                  </div>
                </div>

                <div className="field">
                  <label htmlFor="bio-typing">Typing line</label>
                  <input
                    id="bio-typing"
                    className="input"
                    maxLength={100}
                    placeholder="Designer · Streamer · Maker"
                    value={form.typingText}
                    onChange={(event) => patchForm('typingText', event.target.value)}
                  />
                  <p className="hint">Types itself out under your name. Leave empty to hide it.</p>
                </div>

                <div className="field">
                  <label htmlFor="bio-about">Bio</label>
                  <textarea
                    id="bio-about"
                    className="input"
                    rows={3}
                    maxLength={320}
                    placeholder="A short line about you and what you make."
                    value={form.bio}
                    onChange={(event) => patchForm('bio', event.target.value)}
                  />
                  <p className="hint">{form.bio.length}/320 characters.</p>
                </div>

                <div className="field">
                  <label htmlFor="bio-badges">Badges</label>
                  <input
                    id="bio-badges"
                    className="input"
                    placeholder="Designer, Streamer, Coffee lover"
                    value={form.badges}
                    onChange={(event) => patchForm('badges', event.target.value)}
                  />
                  <p className="hint">Up to 6 badges, separated by commas.</p>
                </div>

                <div className="bio-media-row">
                  <div className="bio-media-preview bio-media-avatar">
                    {bio.avatarUrl ? (
                      <img src={bio.avatarUrl} alt="Current avatar" />
                    ) : (
                      <UserRound size={22} aria-hidden="true" />
                    )}
                  </div>
                  <div className="bio-media-actions">
                    <span className="field-label">Avatar</span>
                    <div className="bio-media-buttons">
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm"
                        onClick={() => avatarInput.current?.click()}
                        disabled={mediaBusy !== null}
                      >
                        {mediaBusy === 'avatar' ? <Spinner size={14} /> : <Upload size={14} aria-hidden="true" />}
                        {bio.avatarUrl ? 'Replace' : 'Upload avatar'}
                      </button>
                      {bio.avatarUrl && (
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => clearImage('avatar')}
                          disabled={mediaBusy !== null}
                        >
                          Remove
                        </button>
                      )}
                    </div>
                    <p className="hint">Square images look best. PNG, JPG, WebP, GIF, or AVIF up to 5 MB.</p>
                  </div>
                  <input
                    ref={avatarInput}
                    type="file"
                    accept={IMAGE_TYPES}
                    className="sr-only"
                    tabIndex={-1}
                    aria-hidden="true"
                    onChange={(event) => void pickImage('avatar', event.target.files?.[0], event.target)}
                  />
                </div>
              </div>
            </section>

            {/* -------------------------------------------------- links */}
            <section className="panel settings-panel" aria-labelledby="bio-links-title">
              <header className="panel-head">
                <div>
                  <h2 id="bio-links-title">
                    <Plus size={17} aria-hidden="true" /> Links
                  </h2>
                  <p className="panel-sub">
                    {links.length} of 40 slots used. Social links show as round icon buttons; the rest become
                    full-width buttons.
                  </p>
                </div>
                <div className="bio-head-actions">
                  <button type="button" className="btn btn-ghost btn-sm" onClick={() => addLink('link')} disabled={links.length >= 40}>
                    <Plus size={14} aria-hidden="true" /> Add link
                  </button>
                  <button type="button" className="btn btn-ghost btn-sm" onClick={() => addLink('social')} disabled={links.length >= 40}>
                    <Plus size={14} aria-hidden="true" /> Add social
                  </button>
                </div>
              </header>

              {links.length === 0 ? (
                <p className="panel-empty">No links yet. Add your first link, or a row of social icons.</p>
              ) : (
                <ol className="bio-link-list">
                  {links.map((link, index) => {
                    const label = link.title.trim() || (link.kind === 'social' ? iconLabel(link.icon) : `Link ${index + 1}`);
                    return (
                      <li key={link.key} className={`bio-link-edit ${link.enabled ? '' : 'is-off'}`.trim()}>
                        <div className="bio-link-edit-head">
                          <span className="bio-link-order">{index + 1}</span>
                          <div className="bio-seg bio-seg-sm" role="group" aria-label={`Kind for ${label}`}>
                            <button
                              type="button"
                              aria-pressed={link.kind === 'link'}
                              onClick={() => updateLink(link.key, { kind: 'link', icon: link.kind === 'social' && link.icon !== 'link' ? link.icon : 'link' })}
                            >
                              Link
                            </button>
                            <button
                              type="button"
                              aria-pressed={link.kind === 'social'}
                              onClick={() => updateLink(link.key, { kind: 'social', icon: link.kind === 'link' ? 'instagram' : link.icon })}
                            >
                              Social
                            </button>
                          </div>
                          <span className="bio-link-clicks">
                            {link.clicks} click{link.clicks === 1 ? '' : 's'}
                          </span>
                          <div className="bio-link-edit-tools">
                            <button
                              type="button"
                              className="icon-btn icon-btn-sm"
                              onClick={() => moveLink(index, -1)}
                              disabled={index === 0}
                              aria-label={`Move ${label} up`}
                            >
                              <ArrowUp size={15} aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              className="icon-btn icon-btn-sm"
                              onClick={() => moveLink(index, 1)}
                              disabled={index === links.length - 1}
                              aria-label={`Move ${label} down`}
                            >
                              <ArrowDown size={15} aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              role="switch"
                              aria-checked={link.enabled}
                              aria-label={`Show ${label} on the page`}
                              className="switch"
                              onClick={() => updateLink(link.key, { enabled: !link.enabled })}
                            >
                              <span />
                            </button>
                            <button
                              type="button"
                              className="icon-btn icon-btn-sm icon-btn-danger"
                              onClick={() => removeLink(link.key)}
                              aria-label={`Remove ${label}`}
                            >
                              <Trash2 size={15} aria-hidden="true" />
                            </button>
                          </div>
                        </div>
                        <div className={`bio-link-edit-grid ${link.kind === 'social' ? 'is-social' : ''}`.trim()}>
                          <div className="field">
                            <label htmlFor={`bio-link-url-${link.key}`}>URL</label>
                            <input
                              id={`bio-link-url-${link.key}`}
                              className="input"
                              placeholder="https://example.com"
                              inputMode="url"
                              autoCapitalize="none"
                              spellCheck={false}
                              value={link.url}
                              onChange={(event) => updateLink(link.key, { url: event.target.value })}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor={`bio-link-title-${link.key}`}>
                              {link.kind === 'social' ? 'Label (optional)' : 'Title'}
                            </label>
                            <input
                              id={`bio-link-title-${link.key}`}
                              className="input"
                              maxLength={70}
                              placeholder={link.kind === 'social' ? iconLabel(link.icon) : 'My portfolio'}
                              value={link.title}
                              onChange={(event) => updateLink(link.key, { title: event.target.value })}
                            />
                          </div>
                          {link.kind === 'link' && (
                            <div className="field">
                              <label htmlFor={`bio-link-sub-${link.key}`}>Note (optional)</label>
                              <input
                                id={`bio-link-sub-${link.key}`}
                                className="input"
                                maxLength={90}
                                placeholder="Short line under the title"
                                value={link.subtitle}
                                onChange={(event) => updateLink(link.key, { subtitle: event.target.value })}
                              />
                            </div>
                          )}
                          <div className="field">
                            <label htmlFor={`bio-link-icon-${link.key}`}>Icon</label>
                            <select
                              id={`bio-link-icon-${link.key}`}
                              className="input"
                              value={link.icon}
                              onChange={(event) => updateLink(link.key, { icon: event.target.value })}
                            >
                              {BIO_ICONS.map((icon) => (
                                <option key={icon.id} value={icon.id}>
                                  {icon.label}
                                </option>
                              ))}
                            </select>
                          </div>
                        </div>
                      </li>
                    );
                  })}
                </ol>
              )}
            </section>

            {/* -------------------------------------------------- style */}
            <section className="panel settings-panel" aria-labelledby="bio-style-title">
              <header className="panel-head">
                <div>
                  <h2 id="bio-style-title">Look</h2>
                  <p className="panel-sub">Background, colors, buttons, type, and motion.</p>
                </div>
              </header>
              <div className="form settings-form">
                <div className="field">
                  <span className="field-label" id="bio-bgtype-label">
                    Background
                  </span>
                  <div className="bio-seg" role="group" aria-labelledby="bio-bgtype-label">
                    {(
                      [
                        ['gradient', 'Gradient'],
                        ['color', 'Solid color'],
                        ['image', 'Image'],
                      ] as [BgType, string][]
                    ).map(([value, label]) => (
                      <button
                        key={value}
                        type="button"
                        aria-pressed={form.bgType === value}
                        onClick={() => {
                          if (value === 'image' && !bio.bgImageUrl) {
                            patchForm('bgType', 'image');
                            backgroundInput.current?.click();
                          } else {
                            patchForm('bgType', value);
                          }
                        }}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                {form.bgType === 'gradient' && (
                  <div className="field">
                    <span className="field-label">Gradient</span>
                    <div className="bio-gradient-grid" role="group" aria-label="Gradient presets">
                      {BIO_GRADIENTS.map((gradient) => (
                        <button
                          key={gradient.id}
                          type="button"
                          className="bio-gradient"
                          aria-pressed={form.bgGradient === gradient.id}
                          onClick={() => patchForm('bgGradient', gradient.id)}
                        >
                          <span className="bio-gradient-chip" style={{ background: gradient.swatch }} aria-hidden="true" />
                          {gradient.label}
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                {form.bgType === 'color' && (
                  <div className="field">
                    <span className="field-label">Background color</span>
                    <ColorField
                      value={isHex(form.bgColor) ? form.bgColor : '#0b0c0f'}
                      onChange={(color) => patchForm('bgColor', color)}
                    />
                  </div>
                )}

                {form.bgType === 'image' && (
                  <div className="bio-bg-upload">
                    {bio.bgImageUrl ? (
                      <div className="bio-bg-thumb">
                        <img src={bio.bgImageUrl} alt="Current background" />
                      </div>
                    ) : (
                      <div className="bio-bg-thumb bio-bg-empty">
                        <ImageIcon size={22} aria-hidden="true" />
                      </div>
                    )}
                    <div className="bio-media-actions">
                      <span className="field-label">Background image</span>
                      <div className="bio-media-buttons">
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          onClick={() => backgroundInput.current?.click()}
                          disabled={mediaBusy !== null}
                        >
                          {mediaBusy === 'background' ? <Spinner size={14} /> : <Upload size={14} aria-hidden="true" />}
                          {bio.bgImageUrl ? 'Replace image' : 'Upload image'}
                        </button>
                        {bio.bgImageUrl && (
                          <button
                            type="button"
                            className="btn btn-ghost btn-sm"
                            onClick={() => clearImage('background')}
                            disabled={mediaBusy !== null}
                          >
                            Remove
                          </button>
                        )}
                      </div>
                      <p className="hint">Wide images work best. A dark overlay keeps your text readable.</p>
                    </div>
                    <input
                      ref={backgroundInput}
                      type="file"
                      accept={IMAGE_TYPES}
                      className="sr-only"
                      tabIndex={-1}
                      aria-hidden="true"
                      onChange={(event) => void pickImage('background', event.target.files?.[0], event.target)}
                    />
                  </div>
                )}

                <div className="form-row">
                  <div className="field">
                    <span className="field-label">Accent color</span>
                    <ColorField
                      value={isHex(form.accentColor) ? form.accentColor : '#ff6a35'}
                      onChange={(color) => patchForm('accentColor', color)}
                    />
                  </div>
                  <div className="field">
                    <span className="field-label">Text color</span>
                    <ColorField
                      value={isHex(form.textColor) ? form.textColor : '#f4f0e7'}
                      onChange={(color) => patchForm('textColor', color)}
                    />
                  </div>
                </div>

                <div className="bio-option-grid">
                  <div className="field">
                    <span className="field-label" id="bio-button-style-label">
                      Button style
                    </span>
                    <div className="bio-seg" role="group" aria-labelledby="bio-button-style-label">
                      {BIO_BUTTON_STYLES.map((option) => (
                        <button
                          key={option.id}
                          type="button"
                          aria-pressed={form.buttonStyle === option.id}
                          onClick={() => patchForm('buttonStyle', option.id as ButtonStyle)}
                        >
                          {option.label}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="field">
                    <span className="field-label" id="bio-font-label">
                      Font
                    </span>
                    <div className="bio-seg" role="group" aria-labelledby="bio-font-label">
                      {BIO_FONTS.map((option) => (
                        <button
                          key={option.id}
                          type="button"
                          aria-pressed={form.font === option.id}
                          onClick={() => patchForm('font', option.id as FontId)}
                        >
                          {option.label}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="field">
                    <span className="field-label" id="bio-effect-label">
                      Effect
                    </span>
                    <div className="bio-seg" role="group" aria-labelledby="bio-effect-label">
                      {BIO_EFFECTS.map((option) => (
                        <button
                          key={option.id}
                          type="button"
                          aria-pressed={form.effect === option.id}
                          onClick={() => patchForm('effect', option.id as EffectId)}
                        >
                          {option.label}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="field">
                  <label htmlFor="bio-footer">Footer line</label>
                  <input
                    id="bio-footer"
                    className="input"
                    maxLength={100}
                    placeholder="Business inquiries: hi@example.com"
                    value={form.footerText}
                    onChange={(event) => patchForm('footerText', event.target.value)}
                  />
                </div>
              </div>
            </section>

            {/* -------------------------------------------------- domains */}
            <section className="panel settings-panel" aria-labelledby="bio-domains-title">
              <header className="panel-head">
                <div>
                  <h2 id="bio-domains-title">
                    <Globe size={17} aria-hidden="true" /> Custom domains
                  </h2>
                  <p className="panel-sub">
                    Connect a domain you own to Swoopd and your bio page opens at its root. {bio.domains.length} of{' '}
                    {bio.domainLimit} connected.
                  </p>
                </div>
              </header>

              {bio.domains.length > 0 && (
                <ul className="bio-domain-list">
                  {bio.domains.map((domain) => {
                    const seen = formatDay(domain.lastSeenAt);
                    const txtName = `_swoopd.${domain.hostname}`;
                    const txtValue = `swoopd-verify=${domain.verificationToken}`;
                    return (
                      <li key={domain.id} className="bio-domain-item">
                        <div className="bio-domain-row">
                          <span className="bio-domain-icon" aria-hidden="true">
                            <Globe size={16} />
                          </span>
                          <span className="bio-domain-text">
                            <strong className="mono">{domain.hostname}</strong>
                            <span className="bio-domain-meta">
                              {domain.verified ? (
                                <span className="badge badge-ok">Verified</span>
                              ) : (
                                <span className="badge badge-warn">Waiting for DNS</span>
                              )}
                              <span>{seen ? `Last visit ${seen}` : 'No visits yet'}</span>
                            </span>
                          </span>
                          {!domain.verified && (
                            <button
                              type="button"
                              className="btn btn-sm btn-ghost"
                              onClick={() => void verifyDomain(domain.id, domain.hostname)}
                              disabled={verifyingId !== null || domainBusy}
                            >
                              {verifyingId === domain.id ? (
                                <Spinner size={14} />
                              ) : (
                                <ShieldCheck size={14} aria-hidden="true" />
                              )}
                              {verifyingId === domain.id ? 'Checking…' : 'Verify'}
                            </button>
                          )}
                          <button
                            type="button"
                            className="icon-btn icon-btn-sm icon-btn-danger"
                            onClick={() => void removeDomain(domain.id, domain.hostname)}
                            disabled={domainBusy || verifyingId !== null}
                            aria-label={`Remove ${domain.hostname}`}
                          >
                            <Trash2 size={15} aria-hidden="true" />
                          </button>
                        </div>
                        {!domain.verified && (
                          <div className="bio-domain-dns">
                            <p>
                              Add this TXT record at your DNS provider, then select <strong>Verify</strong>. DNS
                              changes can take a few minutes to show up.
                            </p>
                            <div className="bio-domain-record">
                              <span className="bio-dns-label">Name</span>
                              <code>{txtName}</code>
                              <CopyButton text={txtName} label="Copy name" iconOnly title="Copy TXT record name" />
                            </div>
                            <div className="bio-domain-record">
                              <span className="bio-dns-label">Value</span>
                              <code>{txtValue}</code>
                              <CopyButton text={txtValue} label="Copy value" iconOnly title="Copy TXT record value" />
                            </div>
                          </div>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}

              <div className="bio-domain-add">
                <div className="field">
                  <label htmlFor="bio-domain-input">Add a domain</label>
                  <div className="bio-domain-form">
                    <input
                      id="bio-domain-input"
                      className="input"
                      placeholder="links.example.com"
                      autoCapitalize="none"
                      spellCheck={false}
                      value={domainInput}
                      onChange={(event) => setDomainInput(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                          event.preventDefault();
                          void connectDomain();
                        }
                      }}
                      disabled={bio.domains.length >= bio.domainLimit}
                    />
                    <button
                      type="button"
                      className="btn btn-primary"
                      onClick={() => void connectDomain()}
                      disabled={domainBusy || !domainInput.trim() || bio.domains.length >= bio.domainLimit}
                    >
                      {domainBusy ? <Spinner size={16} /> : <Plus size={16} aria-hidden="true" />}
                      Connect
                    </button>
                  </div>
                </div>
                {bio.domains.length >= bio.domainLimit && (
                  <p className="hint">You reached the limit of {bio.domainLimit} domains. Remove one to add another.</p>
                )}
                <div className="bio-dns">
                  <h3>How to connect a domain</h3>
                  <ol>
                    <li>
                      In your DNS provider, create a <span className="mono">CNAME</span> record for{' '}
                      <span className="mono">links.example.com</span> that points to{' '}
                      <span className="mono">{hostTarget}</span>.
                    </li>
                    <li>
                      For an apex domain like <span className="mono">example.com</span>, use an{' '}
                      <span className="mono">ALIAS</span> or <span className="mono">A</span> record to the same
                      server as <span className="mono">{hostTarget}</span>.
                    </li>
                    <li>
                      Add the domain above. Swoopd shows a <span className="mono">TXT</span> record for it.
                    </li>
                    <li>
                      Create that <span className="mono">TXT</span> record at your DNS provider, then select{' '}
                      <strong>Verify</strong> beside the domain.
                    </li>
                    <li>
                      After verification, your bio page opens at the domain over HTTPS. The server gets the certificate
                      for the new domain automatically.
                    </li>
                  </ol>
                  <p className="hint">
                    Keep ports 80 and 443 open so the server can get an HTTPS certificate for the new domain. A domain
                    that is not verified does not serve your bio page.
                  </p>
                </div>
              </div>
            </section>
          </div>

          {/* ------------------------------------------------- preview */}
          <aside className="bio-builder-side" aria-label="Preview">
            <div className="panel bio-preview-panel">
              <header className="panel-head">
                <div>
                  <h2>Live preview</h2>
                  <p className="panel-sub">This is how visitors see your page. Links do not open in the preview.</p>
                </div>
              </header>
              <div className="bio-preview-frame">
                <BioView data={preview} interactive={false} />
              </div>
              <div className="bio-preview-foot">
                <p className="bio-preview-url mono">
                  {bio.baseUrl}
                  {form.slug.trim() && form.slug.trim() !== bio.slug ? `/bio/${form.slug.trim()}` : bio.path}
                </p>
                <div className="bio-preview-actions">
                  <CopyButton
                    text={`${bio.baseUrl}/bio/${form.slug.trim() || bio.slug}`}
                    label="Copy link"
                    copiedLabel="Copied"
                  />
                  <a
                    className="btn btn-ghost btn-sm"
                    href={`${bio.baseUrl}${bio.path}`}
                    target="_blank"
                    rel="noreferrer"
                  >
                    <ExternalLink size={14} aria-hidden="true" /> Open
                  </a>
                </div>
              </div>
              {dirty && (
                <p className="bio-unsaved">
                  <RotateCcw size={14} aria-hidden="true" /> You have unsaved changes. Use “Save changes” at the top.
                </p>
              )}
            </div>
          </aside>
        </div>
      )}
    </>
  );
}
