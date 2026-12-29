import { useNavigate } from 'react-router-dom';
import {
  Archive,
  Clock,
  Download,
  Eye,
  File as FileIcon,
  FileText,
  Film,
  Folder as FolderIcon,
  Image as ImageIcon,
  Lock,
  Music,
  Pencil,
  Trash2,
} from 'lucide-react';
import type { FileItem } from '../../api';
import {
  expiryLabel,
  fileKind,
  formatBytes,
  isPreviewableImage,
  parseDate,
  timeAgo,
  type FileKind,
} from '../../lib/format';
import { CopyButton } from '../../components/CopyButton';

export function KindIcon({ kind, size = 18 }: { kind: FileKind; size?: number }) {
  switch (kind) {
    case 'image':
      return <ImageIcon size={size} aria-hidden="true" />;
    case 'video':
      return <Film size={size} aria-hidden="true" />;
    case 'audio':
      return <Music size={size} aria-hidden="true" />;
    case 'document':
      return <FileText size={size} aria-hidden="true" />;
    case 'archive':
      return <Archive size={size} aria-hidden="true" />;
    default:
      return <FileIcon size={size} aria-hidden="true" />;
  }
}

export function isExpired(file: FileItem): boolean {
  const date = parseDate(file.expiresAt);
  return !!date && date.getTime() <= Date.now();
}

interface FileActionsProps {
  file: FileItem;
  onEdit?: (file: FileItem) => void;
  onDelete?: (file: FileItem) => void;
  compact?: boolean;
}

export function FileQuickActions({ file, onEdit, onDelete, compact = false }: FileActionsProps) {
  return (
    <div className={`file-actions ${compact ? 'is-compact' : ''}`.trim()}>
      <CopyButton text={file.url} label="Copy link" copiedLabel="Copied" />
      <a
        className="icon-btn"
        href={`${file.rawUrl}?download=1`}
        title="Download"
        aria-label={`Download ${file.originalName}`}
      >
        <Download size={16} aria-hidden="true" />
      </a>
      {onEdit && (
        <button
          type="button"
          className="icon-btn"
          onClick={() => onEdit(file)}
          title="Edit"
          aria-label={`Edit ${file.originalName}`}
        >
          <Pencil size={16} aria-hidden="true" />
        </button>
      )}
      {onDelete && (
        <button
          type="button"
          className="icon-btn icon-btn-danger"
          onClick={() => onDelete(file)}
          title="Delete"
          aria-label={`Delete ${file.originalName}`}
        >
          <Trash2 size={16} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}

export function FileTags({ file, max = 3 }: { file: FileItem; max?: number }) {
  const shown = file.tags.slice(0, max);
  const extra = file.tags.length - shown.length;
  if (file.tags.length === 0 && !file.folderName) return null;
  return (
    <div className="file-tags">
      {file.folderName && (
        <span className="tag-chip tag-chip-folder">
          <FolderIcon size={11} aria-hidden="true" />
          {file.folderName}
        </span>
      )}
      {shown.map((tag) => (
        <span key={tag.id} className="tag-chip">
          <span className="tag-dot" style={{ background: tag.color }} aria-hidden="true" />
          {tag.name}
        </span>
      ))}
      {extra > 0 && <span className="tag-chip tag-chip-more">+{extra}</span>}
    </div>
  );
}

export function FileFlags({ file }: { file: FileItem }) {
  const expired = isExpired(file);
  return (
    <div className="file-flags">
      {file.passwordProtected && (
        <span className="badge badge-neutral">
          <Lock size={11} aria-hidden="true" /> Password
        </span>
      )}
      {file.expiresAt && (
        <span className={`badge ${expired ? 'badge-danger' : 'badge-neutral'}`}>
          <Clock size={11} aria-hidden="true" /> {expired ? 'Expired' : expiryLabel(file.expiresAt)}
        </span>
      )}
      <span className="badge badge-neutral">
        <Eye size={11} aria-hidden="true" /> {file.views}
        {file.maxViews ? ` / ${file.maxViews}` : ''}
      </span>
    </div>
  );
}

interface FileCardProps {
  file: FileItem;
  onEdit?: (file: FileItem) => void;
  onDelete?: (file: FileItem) => void;
  selectable?: boolean;
  selected?: boolean;
  onSelectToggle?: (file: FileItem) => void;
}

function SelectBox({
  file,
  selected,
  onToggle,
  className = '',
}: {
  file: FileItem;
  selected: boolean;
  onToggle: (file: FileItem) => void;
  className?: string;
}) {
  return (
    <label className={`file-select ${className}`.trim()}>
      <input
        type="checkbox"
        checked={selected}
        onChange={() => onToggle(file)}
        aria-label={`Select ${file.originalName}`}
      />
    </label>
  );
}

export function FileCard({ file, onEdit, onDelete, selectable, selected = false, onSelectToggle }: FileCardProps) {
  const kind = fileKind(file.mime);
  return (
    <article className={`file-card ${selected ? 'is-selected' : ''}`.trim()} data-kind={kind}>
      {selectable && onSelectToggle && (
        <SelectBox file={file} selected={selected} onToggle={onSelectToggle} className="file-select-card" />
      )}
      <div className={`file-thumb kind-${kind}`}>
        {isPreviewableImage(file.mime) ? (
          <img src={file.thumbnailUrl} alt="" loading="lazy" decoding="async" />
        ) : (
          <KindIcon kind={kind} size={32} />
        )}
        <span className="file-kind-label">{file.extension.toUpperCase()}</span>
      </div>
      <div className="file-body">
        <h3 className="file-name" title={file.originalName}>
          {file.originalName}
        </h3>
        <p className="file-meta">
          {formatBytes(file.size)} · {timeAgo(file.createdAt)}
        </p>
        <FileFlags file={file} />
        <FileTags file={file} />
      </div>
      <FileQuickActions file={file} onEdit={onEdit} onDelete={onDelete} />
    </article>
  );
}

export function FileListRow({ file, onEdit, onDelete, selectable, selected = false, onSelectToggle }: FileCardProps) {
  const kind = fileKind(file.mime);
  return (
    <article className={`file-row ${selected ? 'is-selected' : ''}`.trim()}>
      <div className="file-row-main">
        {selectable && onSelectToggle && (
          <SelectBox file={file} selected={selected} onToggle={onSelectToggle} />
        )}
        <div className={`file-thumb file-thumb-sm kind-${kind}`}>
          {isPreviewableImage(file.mime) ? (
            <img src={file.thumbnailUrl} alt="" loading="lazy" decoding="async" />
          ) : (
            <KindIcon kind={kind} size={20} />
          )}
        </div>
        <div className="file-row-text">
          <h3 className="file-name" title={file.originalName}>
            {file.originalName}
          </h3>
          <p className="file-meta">
            {formatBytes(file.size)} · {timeAgo(file.createdAt)} · <span className="mono">/{file.name}</span>
          </p>
        </div>
      </div>
      <div className="file-row-detail">
        <FileFlags file={file} />
        <FileTags file={file} />
      </div>
      <FileQuickActions file={file} onEdit={onEdit} onDelete={onDelete} compact />
    </article>
  );
}

/** Point the visitor at the Files page, filtered to a folder or tag. */
export function useOpenFiles() {
  const navigate = useNavigate();
  return (params: Record<string, string>) => {
    const query = new URLSearchParams(params).toString();
    navigate(`/dashboard/files${query ? `?${query}` : ''}`);
  };
}
