import { useEffect, useState, type FormEvent } from 'react';
import { Modal } from '../../components/Modal';
import { Spinner } from '../../components/Bits';
import { ColorField } from './ColorField';
import { ApiError } from '../../api';

interface NameColorDialogProps {
  open: boolean;
  title: string;
  description?: string;
  nameLabel: string;
  namePlaceholder?: string;
  nameMax: number;
  nameHint?: string;
  initialName: string;
  initialColor: string;
  submitLabel: string;
  onClose: () => void;
  onSubmit: (body: { name: string; color: string }) => Promise<void>;
}

/** Shared create/edit dialog for folders and tags. */
export function NameColorDialog({
  open,
  title,
  description,
  nameLabel,
  namePlaceholder,
  nameMax,
  nameHint,
  initialName,
  initialColor,
  submitLabel,
  onClose,
  onSubmit,
}: NameColorDialogProps) {
  const [name, setName] = useState(initialName);
  const [color, setColor] = useState(initialColor);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    setName(initialName);
    setColor(initialColor);
    setError(null);
    setBusy(false);
  }, [open, initialName, initialColor]);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError(`Enter a ${nameLabel.toLowerCase()}.`);
      return;
    }
    if (!/^#[0-9a-fA-F]{6}$/.test(color)) {
      setError('Pick a color with the swatches or the color picker.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit({ name: trimmed, color });
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : 'Could not save. Try again.');
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!busy) onClose();
      }}
      title={title}
      description={description}
      size="sm"
      footer={
        <>
          <button type="button" className="btn btn-ghost" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="submit" form="name-color-form" className="btn btn-primary" disabled={busy}>
            {busy ? <Spinner size={16} /> : null}
            {busy ? 'Saving…' : submitLabel}
          </button>
        </>
      }
    >
      <form id="name-color-form" className="form" onSubmit={submit} noValidate>
        <div className="field">
          <label htmlFor="name-color-name">{nameLabel}</label>
          <input
            id="name-color-name"
            className="input"
            value={name}
            maxLength={nameMax}
            placeholder={namePlaceholder}
            onChange={(event) => setName(event.target.value)}
            data-autofocus
            required
          />
          {nameHint && <p className="hint">{nameHint}</p>}
        </div>
        <div className="field">
          <span className="field-label">Color</span>
          <ColorField value={color} onChange={setColor} />
        </div>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
      </form>
    </Modal>
  );
}
