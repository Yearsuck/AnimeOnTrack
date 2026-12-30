import { Menu } from "../../components/Menu";

export function OverflowMenu({
  label,
  items,
}: {
  label: string;
  items: { label: string; onClick: () => void; danger?: boolean }[];
}) {
  if (items.length === 0) return null;
  return (
    <div className="card-menu-wrap">
      <Menu
        label={label}
        items={items.map((it) => ({ label: it.label, onSelect: it.onClick, danger: it.danger }))}
      />
    </div>
  );
}
