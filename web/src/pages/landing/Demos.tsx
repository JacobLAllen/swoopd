import { useMemo, useState } from 'react';
import {
  FileText,
  Image as ImageIcon,
  Lock,
  Minus,
  Plus,
  Unlock,
} from 'lucide-react';
import { CopyButton } from '../../components/CopyButton';

function DemoTags({ note }: { note: string }) {
  return (
    <div className="demo-bar">
      <span className="demo-tag">Sample</span>
      <span className="demo-note">{note}</span>
    </div>
  );
}

/* ------------------------------------------------------------- Share demo -- */

const VIEW_CHOICES = [
  { value: 0, label: 'No limit' },
  { value: 10, label: '10' },
  { value: 25, label: '25' },
  { value: 100, label: '100' },
];

const EXPIRY_CHOICES = [
  { value: 'never', label: 'Never' },
  { value: '1d', label: '1 day' },
  { value: '7d', label: '7 days' },
  { value: '30d', label: '30 days' },
];

export function ShareDemo() {
  const [expiry, setExpiry] = useState('7d');
  const [views, setViews] = useState(25);
  const [locked, setLocked] = useState(true);
  const [password, setPassword] = useState('swift-42');
  const link = '/u/k7Qm2xRp.png';

  const expiryLabel = EXPIRY_CHOICES.find((item) => item.value === expiry)?.label ?? '';
  const summary = [
    expiry === 'never' ? 'no expiry' : `expires in ${expiryLabel}`,
    views === 0 ? 'unlimited views' : `${views} views max`,
    locked ? (password.trim() ? 'password on' : 'password on (add one)') : 'no password',
  ].join(' · ');

  return (
    <div className="demo">
      <DemoTags note="A preview of the upload options. Nothing is uploaded here." />
      <div className="demo-receipt" aria-label="Sample upload result">
        <div className="demo-file">
          <span className="demo-file-icon" aria-hidden="true">
            <ImageIcon size={20} />
          </span>
          <span className="demo-file-text">
            <strong>launch-cover.png</strong>
            <span>1.2 MB · image/png</span>
          </span>
        </div>
        <div className="demo-link-row">
          <code className="mono">{link}</code>
          <CopyButton text={`${window.location.origin}${link}`} label="Copy link" copiedLabel="Copied" />
        </div>
        <p className="demo-summary">{summary}</p>
      </div>

      <div className="demo-controls">
        <fieldset className="demo-group">
          <legend>Expires</legend>
          <div className="seg">
            {EXPIRY_CHOICES.map((item) => (
              <button
                key={item.value}
                type="button"
                aria-pressed={expiry === item.value}
                onClick={() => setExpiry(item.value)}
              >
                {item.label}
              </button>
            ))}
          </div>
        </fieldset>
        <fieldset className="demo-group">
          <legend>View limit</legend>
          <div className="seg">
            {VIEW_CHOICES.map((item) => (
              <button
                key={item.value}
                type="button"
                aria-pressed={views === item.value}
                onClick={() => setViews(item.value)}
              >
                {item.label}
              </button>
            ))}
          </div>
        </fieldset>
        <fieldset className="demo-group">
          <legend>Password</legend>
          <div className="seg seg-inline">
            <button type="button" aria-pressed={!locked} onClick={() => setLocked(false)}>
              Off
            </button>
            <button type="button" aria-pressed={locked} onClick={() => setLocked(true)}>
              On
            </button>
            {locked && (
              <input
                className="input demo-password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                aria-label="Sample password"
                placeholder="Set a password"
              />
            )}
          </div>
        </fieldset>
      </div>
      <p className="demo-foot">
        With a password on, visitors see an unlock page. After 10 wrong tries in a minute, they are asked to
        wait.
      </p>
    </div>
  );
}

/* ---------------------------------------------------------- Organize demo -- */

type DemoKind = 'image' | 'document';

interface SampleFile {
  name: string;
  kind: DemoKind;
  folder: string;
  tag: string;
  size: string;
  color: string;
}

const SAMPLE_FILES: SampleFile[] = [
  { name: 'launch-cover.png', kind: 'image', folder: 'Launch week', tag: 'final', size: '1.2 MB', color: '#ff6a35' },
  { name: 'brand-tokens.json', kind: 'document', folder: 'Launch week', tag: 'final', size: '120 B', color: '#ff6a35' },
  { name: 'northwind-hero.png', kind: 'image', folder: 'Clients', tag: 'review', size: '912 KB', color: '#6fae9f' },
  { name: 'release-notes.md', kind: 'document', folder: 'Launch week', tag: 'review', size: '4 KB', color: '#ff6a35' },
  { name: 'analytics-export.csv', kind: 'document', folder: 'Clients', tag: 'archive', size: '3 KB', color: '#6fae9f' },
];

const ORGANIZE_FILTERS = [
  { id: 'all', label: 'All files' },
  { id: 'image', label: 'Images' },
  { id: 'document', label: 'Documents' },
  { id: 'folder:Launch week', label: 'Launch week' },
  { id: 'folder:Clients', label: 'Clients' },
  { id: 'tag:final', label: 'final' },
  { id: 'tag:review', label: 'review' },
];

export function OrganizeDemo() {
  const [filter, setFilter] = useState('all');
  const shown = useMemo(() => {
    if (filter === 'all') return SAMPLE_FILES;
    if (filter.startsWith('folder:')) return SAMPLE_FILES.filter((file) => file.folder === filter.slice(7));
    if (filter.startsWith('tag:')) return SAMPLE_FILES.filter((file) => file.tag === filter.slice(4));
    return SAMPLE_FILES.filter((file) => file.kind === filter);
  }, [filter]);

  return (
    <div className="demo">
      <DemoTags note="Sample data. Try the filters." />
      <div className="chip-row organize-chips" role="group" aria-label="Sample filters">
        {ORGANIZE_FILTERS.map((item) => (
          <button
            key={item.id}
            type="button"
            className="pick-chip"
            aria-pressed={filter === item.id}
            onClick={() => setFilter(item.id)}
          >
            {item.label}
          </button>
        ))}
      </div>
      <div className="organize-list">
        <p className="organize-count" role="status">
          {shown.length} of {SAMPLE_FILES.length} files
        </p>
        <ul>
          {shown.map((file) => (
            <li key={file.name}>
              <span className={`organize-icon ${file.kind === 'image' ? 'is-image' : 'is-doc'}`} aria-hidden="true">
                {file.kind === 'image' ? <ImageIcon size={17} /> : <FileText size={17} />}
              </span>
              <span className="organize-name">
                <strong>{file.name}</strong>
                <span>{file.size}</span>
              </span>
              <span className="tag-chip tag-chip-folder">
                <span className="tag-dot" style={{ background: file.color }} aria-hidden="true" />
                {file.folder}
              </span>
              <span className="tag-chip">{file.tag}</span>
            </li>
          ))}
        </ul>
        {shown.length === 0 && <p className="organize-empty">No sample files match that filter.</p>}
      </div>
    </div>
  );
}

/* -------------------------------------------------------------- Lock demo -- */

export function LockDemo() {
  const [password, setPassword] = useState('swift-42');
  const [views, setViews] = useState(25);
  const [expiry, setExpiry] = useState('7 days');
  const locked = password.trim().length > 0;
  const clipped = Math.max(1, Math.min(999, views));

  return (
    <div className="demo">
      <DemoTags note="A preview of the unlock page and its limits." />
      <div className="lock-layout">
        <div className="lock-preview" aria-label="Sample unlock page preview">
          <span className={`lock-badge ${locked ? 'is-locked' : 'is-open'}`.trim()} aria-hidden="true">
            {locked ? <Lock size={22} /> : <Unlock size={22} />}
          </span>
          <h3>{locked ? 'This file is protected' : 'This file is open to anyone with the link'}</h3>
          <p>
            {locked
              ? 'Enter the password to open “launch-cover.png”.'
              : 'Add a password to put an unlock page in front of “launch-cover.png”.'}
          </p>
          {locked && (
            <div className="lock-preview-form" aria-hidden="true">
              <span className="fake-input">Enter password</span>
              <span className="fake-button">Unlock →</span>
            </div>
          )}
          <p className="lock-preview-meta">
            {expiry} · {clipped} view{clipped === 1 ? '' : 's'} max
          </p>
        </div>
        <div className="lock-controls">
          <div className="field">
            <label htmlFor="demo-lock-password">Password</label>
            <input
              id="demo-lock-password"
              className="input"
              value={password}
              placeholder="Leave empty for no password"
              onChange={(event) => setPassword(event.target.value)}
            />
          </div>
          <div className="field">
            <span className="field-label" id="demo-lock-views-label">
              View limit
            </span>
            <div className="stepper" role="group" aria-labelledby="demo-lock-views-label">
              <button
                type="button"
                onClick={() => setViews((value) => Math.max(1, value - 1))}
                aria-label="Fewer views"
              >
                <Minus size={15} aria-hidden="true" />
              </button>
              <output aria-live="polite">{clipped}</output>
              <button
                type="button"
                onClick={() => setViews((value) => Math.min(999, value + 1))}
                aria-label="More views"
              >
                <Plus size={15} aria-hidden="true" />
              </button>
            </div>
          </div>
          <div className="field">
            <label htmlFor="demo-lock-expiry">Expires</label>
            <select
              id="demo-lock-expiry"
              className="input"
              value={expiry}
              onChange={(event) => setExpiry(event.target.value)}
            >
              <option value="1 hour">In 1 hour</option>
              <option value="1 day">In 1 day</option>
              <option value="7 days">In 7 days</option>
              <option value="30 days">In 30 days</option>
            </select>
          </div>
        </div>
      </div>
    </div>
  );
}
