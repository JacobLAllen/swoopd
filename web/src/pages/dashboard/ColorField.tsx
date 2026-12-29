import { COLOR_SWATCHES } from '../../lib/format';

interface ColorFieldProps {
  value: string;
  onChange: (color: string) => void;
}

/** Preset swatches plus a native color picker. Always yields #rrggbb. */
export function ColorField({ value, onChange }: ColorFieldProps) {
  const safe = /^#[0-9a-fA-F]{6}$/.test(value) ? value : '#6366f1';
  return (
    <div className="color-field">
      <div className="swatches" role="group" aria-label="Preset colors">
        {COLOR_SWATCHES.map((color) => (
          <button
            key={color}
            type="button"
            className="swatch"
            style={{ background: color }}
            aria-label={`Color ${color}`}
            aria-pressed={value.toLowerCase() === color.toLowerCase()}
            onClick={() => onChange(color)}
          />
        ))}
      </div>
      <label className="color-custom">
        <input
          type="color"
          value={safe}
          onChange={(event) => onChange(event.target.value)}
          aria-label="Custom color"
        />
        <span className="mono">{value.toLowerCase()}</span>
      </label>
    </div>
  );
}
