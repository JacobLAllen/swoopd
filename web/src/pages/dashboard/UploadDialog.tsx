import { useEffect, useMemo, useRef, useState, type DragEvent, type FormEvent } from 'react';
import { Link } from 'react-router-dom';
import { CheckCircle2, File as FileIcon, UploadCloud, X } from 'lucide-react';
import { Modal } from '../../components/Modal';
import { Spinner } from '../../components/Bits';
import { CopyButton } from '../../components/CopyButton';
import {
  ApiError,
  listFolders,
  listTags,
  uploadFiles,
  type Folder,
  type Tag,
  type UploadResponse,
} from '../../api';
import { useAuth } from '../../lib/auth';
import { EXPIRY_OPTIONS, UPLOAD_FORMATS, formatBytes, parsePositiveInt } from '../../lib/format';

const MAX_FILES = 20;

interface UploadDialogProps {
  open: boolean;
  initialFolder?: string;
  onClose: () => void;
  onUploaded: (files: UploadResponse['files']) => void;
}

export function UploadDialog({ open, initialFolder, onClose, onUploaded }: UploadDialogProps) {
  const { setup } = useAuth();
  const inputRef = useRef<HTMLInputElement>(null);
  const maxBytes = setup?.maxUploadBytes ?? 100 * 1024 * 1024;
  const maxMb = setup?.maxUploadMb ?? 100;

  const [files, setFiles] = useState<File[]>([]);
  const [folders, setFolders] = useState<Folder[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [folder, setFolder] = useState('');
  const [expiresIn, setExpiresIn] = useState('never');
  const [format, setFormat] = useState('random');
  const [password, setPassword] = useState('');
  const [maxViews, setMaxViews] = useState('');
  const [tagIds, setTagIds] = useState<string[]>([]);
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<UploadResponse | null>(null);

  useEffect(() => {
    if (!open) return;
    setFiles([]);
    setFolder(initialFolder ?? '');
    setExpiresIn('never');
    setFormat('random');
    setPassword('');
    setMaxViews('');
    setTagIds([]);
    setDragging(false);
    setBusy(false);
    setProgress(null);
    setError(null);
    setResult(null);
    let alive = true;
    listFolders()
      .then((list) => alive && setFolders(list))
      .catch(() => undefined);
    listTags()
      .then((list) => alive && setTags(list))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [open, initialFolder]);

  const totalBytes = useMemo(() => files.reduce((sum, file) => sum + file.size, 0), [files]);

  const addFiles = (incoming: File[]) => {
    if (incoming.length === 0) return;
    setError(null);
    const next = [...files];
    for (const file of incoming) {
      if (file.size > maxBytes) {
        setError(`“${file.name}” is larger than the ${maxMb} MB limit per file.`);
        continue;
      }
      const duplicate = next.some(
        (item) => item.name === file.name && item.size === file.size && item.lastModified === file.lastModified,
      );
      if (duplicate) continue;
      if (next.length >= MAX_FILES) {
        setError(`You can upload up to ${MAX_FILES} files at once.`);
        break;
      }
      next.push(file);
    }
    setFiles(next);
  };

  const onDrop = (event: DragEvent<HTMLLabelElement>) => {
    event.preventDefault();
    setDragging(false);
    if (busy) return;
    addFiles(Array.from(event.dataTransfer.files));
  };

  const removeFile = (index: number) => setFiles((list) => list.filter((_, item) => item !== index));
  const toggleTag = (id: string) =>
    setTagIds((list) => (list.includes(id) ? list.filter((item) => item !== id) : [...list, id]));

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (files.length === 0) {
      setError('Add at least one file to upload.');
      return;
    }
    let views: number | undefined;
    if (maxViews.trim()) {
      const parsed = parsePositiveInt(maxViews);
      if (parsed === null || parsed === undefined) {
        setError('Max views must be a whole number of 1 or more.');
        return;
      }
      views = parsed;
    }
    setBusy(true);
    setProgress(0);
    setError(null);
    try {
      const response = await uploadFiles(
        files,
        {
          folder: folder || undefined,
          expiresIn: expiresIn !== 'never' ? expiresIn : undefined,
          password: password.trim() || undefined,
          maxViews: views,
          format,
          tagIds: tagIds.length ? tagIds : undefined,
        },
        (percent) => setProgress(percent),
      );
      setResult(response);
      setBusy(false);
      onUploaded(response.files);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'The upload failed. Try again.');
      setBusy(false);
      setProgress(null);
    }
  };

  const close = () => {
    if (busy) return;
    onClose();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      size="lg"
      title={result ? 'Upload complete' : 'Upload files'}
      description={
        result
          ? `${result.files.length} file${result.files.length === 1 ? '' : 's'} uploaded.`
          : 'Files upload right away. Add the details you want, or keep the defaults.'
      }
      footer={
        result ? (
          <>
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => {
                setResult(null);
                setFiles([]);
                setPassword('');
                setMaxViews('');
                setError(null);
              }}
            >
              Upload more
            </button>
            <Link to="/dashboard/files" className="btn btn-ghost" onClick={close}>
              View in files
            </Link>
            <button type="button" className="btn btn-primary" onClick={close} data-autofocus>
              Done
            </button>
          </>
        ) : (
          <>
            <button type="button" className="btn btn-ghost" onClick={close} disabled={busy}>
              Cancel
            </button>
            <button type="submit" form="upload-form" className="btn btn-primary" disabled={busy || files.length === 0}>
              {busy ? <Spinner size={16} /> : <UploadCloud size={16} aria-hidden="true" />}
              {busy
                ? progress !== null
                  ? `Uploading… ${progress}%`
                  : 'Uploading…'
                : files.length
                  ? `Upload ${files.length} file${files.length === 1 ? '' : 's'}`
                  : 'Upload files'}
            </button>
          </>
        )
      }
    >
      {result ? (
        <div className="upload-result">
          <p className="upload-result-head">
            <CheckCircle2 size={18} aria-hidden="true" /> Public links are ready to copy.
          </p>
          <ul className="upload-result-list">
            {result.files.map((file) => (
              <li key={file.id}>
                <span className="upload-result-name" title={file.originalName}>
                  {file.originalName}
                </span>
                <span className="upload-result-url mono" title={file.url}>
                  {file.url}
                </span>
                <CopyButton text={file.url} label="Copy link" copiedLabel="Copied" />
              </li>
            ))}
          </ul>
        </div>
      ) : (
        <form id="upload-form" className="form upload-form" onSubmit={onSubmit} noValidate>
          <label
            className={`dropzone ${dragging ? 'is-drag' : ''}`.trim()}
            htmlFor="upload-files"
            onDragOver={(event) => {
              event.preventDefault();
              if (!busy) setDragging(true);
            }}
            onDragLeave={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDragging(false);
            }}
            onDrop={onDrop}
          >
            <input
              id="upload-files"
              ref={inputRef}
              className="sr-only"
              type="file"
              multiple
              data-autofocus
              onChange={(event) => {
                if (event.target.files) addFiles(Array.from(event.target.files));
                event.target.value = '';
              }}
            />
            <UploadCloud size={26} aria-hidden="true" />
            <span className="dropzone-title">Drop files here, or choose files</span>
            <span className="dropzone-hint">
              Up to {MAX_FILES} files, {maxMb} MB each.
            </span>
          </label>

          {files.length > 0 && (
            <ul className="upload-list" aria-label="Selected files">
              {files.map((file, index) => (
                <li key={`${file.name}-${file.size}-${file.lastModified}`}>
                  <FileIcon size={16} aria-hidden="true" />
                  <span className="upload-list-name" title={file.name}>
                    {file.name}
                  </span>
                  <span className="upload-list-size">{formatBytes(file.size)}</span>
                  <button
                    type="button"
                    className="icon-btn icon-btn-sm"
                    onClick={() => removeFile(index)}
                    aria-label={`Remove ${file.name}`}
                    disabled={busy}
                  >
                    <X size={14} aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
          )}
          {files.length > 1 && (
            <p className="hint">
              {files.length} files · {formatBytes(totalBytes)}
            </p>
          )}

          <div className="form-row">
            <div className="field">
              <label htmlFor="upload-folder">Folder</label>
              <select
                id="upload-folder"
                className="input"
                value={folder}
                onChange={(event) => setFolder(event.target.value)}
                disabled={busy}
              >
                <option value="">No folder</option>
                {folders.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="upload-expiry">Expires</label>
              <select
                id="upload-expiry"
                className="input"
                value={expiresIn}
                onChange={(event) => setExpiresIn(event.target.value)}
                disabled={busy}
              >
                {EXPIRY_OPTIONS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="form-row">
            <div className="field">
              <label htmlFor="upload-format">File name</label>
              <select
                id="upload-format"
                className="input"
                value={format}
                onChange={(event) => setFormat(event.target.value)}
                disabled={busy}
              >
                {UPLOAD_FORMATS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="upload-maxviews">Max views</label>
              <input
                id="upload-maxviews"
                className="input"
                inputMode="numeric"
                placeholder="No limit"
                value={maxViews}
                onChange={(event) => setMaxViews(event.target.value.replace(/[^\d]/g, ''))}
                disabled={busy}
              />
            </div>
          </div>

          <div className="field">
            <label htmlFor="upload-password">Password</label>
            <input
              id="upload-password"
              className="input"
              type="password"
              autoComplete="new-password"
              placeholder="No password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              disabled={busy}
            />
            <p className="hint">Visitors must enter it on the unlock page before they see the file.</p>
          </div>

          {tags.length > 0 && (
            <fieldset className="field tag-fieldset">
              <legend>Tags</legend>
              <div className="chip-row">
                {tags.map((tag) => (
                  <button
                    key={tag.id}
                    type="button"
                    className="pick-chip"
                    aria-pressed={tagIds.includes(tag.id)}
                    onClick={() => toggleTag(tag.id)}
                    disabled={busy}
                  >
                    <span className="tag-dot" style={{ background: tag.color }} aria-hidden="true" />
                    {tag.name}
                  </button>
                ))}
              </div>
            </fieldset>
          )}

          {busy && progress !== null && (
            <div
              className="progress"
              role="progressbar"
              aria-label="Upload progress"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={progress}
            >
              <span style={{ width: `${progress}%` }} />
            </div>
          )}
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
        </form>
      )}
    </Modal>
  );
}
