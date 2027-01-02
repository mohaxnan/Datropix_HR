import { type ReactNode, useId } from 'react';

/** One value of a setting as a card. `children`: what belongs to it alone, under its words and outside of its label. */
export function Choice({ name, checked, label, about, onChange, disabled = false, children }: { name: string; checked: boolean; label: string; about: string; onChange: () => void; disabled?: boolean; children?: ReactNode }) {
  const id = useId();
  return (
    <div className="rounded-card border border-border px-4 py-3.5 text-sm hover:bg-muted has-[[type=radio]:checked]:border-foreground has-[[type=radio]:checked]:hover:bg-card">
      <label className={`flex items-start justify-between gap-4 ${disabled ? '' : 'cursor-pointer'}`}>
        <span>
          <span id={`${id}-name`} className="font-semibold">
            {label}
          </span>
          <span id={`${id}-about`} className="block text-muted-foreground">
            {about}
          </span>
        </span>
        {/* The name is the value; what it means is its description, not a part of the name. */}
        <input type="radio" name={name} className="mt-0.5 size-4.5 shrink-0 accent-primary" checked={checked} disabled={disabled} onChange={onChange} aria-labelledby={`${id}-name`} aria-describedby={`${id}-about`} />
      </label>
      {children}
    </div>
  );
}
