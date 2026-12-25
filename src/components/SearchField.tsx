import { Icon } from "./Icon";

/** The search box every screen uses: icon, hidden label, "/" shortcut target. */
export function SearchField({
  id,
  label,
  value,
  onChange,
  placeholder,
  className = "",
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  placeholder: string;
  className?: string;
}) {
  return (
    <div className={`search ${className}`.trim()}>
      <span className="icon" aria-hidden="true">
        <Icon name="search" />
      </span>
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <input
        id={id}
        type="search"
        className="input"
        data-shortcut-search
        placeholder={placeholder}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
    </div>
  );
}
