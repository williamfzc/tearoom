// Hover-revealed row action menu in the workspace navigation rail.
// Shares ContextMenuItem definitions with right-click menus via Radix DropdownMenu.
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Icon } from "../../components/Icon";
import type { ContextMenuItem } from "../../components/ContextMenu";

function normalizeItems(raw: ContextMenuItem[]): ContextMenuItem[] {
  const out: ContextMenuItem[] = [];
  for (const item of raw) {
    if (item.kind === "separator") {
      if (out.length && out[out.length - 1]?.kind !== "separator") out.push(item);
    } else {
      out.push(item);
    }
  }
  while (out.length && out[out.length - 1]?.kind === "separator") out.pop();
  return out;
}

export function RailRowMenu({ label, items }: { label: string; items: ContextMenuItem[] }) {
  const normalized = normalizeItems(items);
  if (!normalized.some((item) => item.kind !== "separator")) return null;
  return (
    <Dropdown.Root modal={false}>
      <Dropdown.Trigger asChild>
        <button
          type="button"
          className="rail-row-btn rail-row-menu-btn"
          aria-label={label}
          title={label}
        >
          <Icon name="more" size={14} />
        </button>
      </Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content className="menu-panel floating-menu rail-row-menu" align="end" sideOffset={4}>
          {normalized.map((item, index) => item.kind === "separator"
            ? <Dropdown.Separator key={`sep-${index}`} className="menu-separator" />
            : (
              <Dropdown.Item
                key={`${item.label}-${index}`}
                className={item.danger ? "menu-item is-danger" : "menu-item"}
                disabled={item.disabled}
                onSelect={() => void item.action()}
              >
                {item.label}
              </Dropdown.Item>
            ))}
        </Dropdown.Content>
      </Dropdown.Portal>
    </Dropdown.Root>
  );
}
