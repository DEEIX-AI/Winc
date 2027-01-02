import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { create } from "zustand";
import { IconChevron } from "../../icons/Icons";

export interface MenuItem {
  label?: string;
  danger?: boolean;
  disabled?: boolean;
  separator?: boolean;
  shortcut?: string;
  children?: MenuItem[];
  onClick?: () => void;
}

interface MenuStore {
  open: boolean;
  x: number;
  y: number;
  items: MenuItem[];
  show: (x: number, y: number, items: MenuItem[]) => void;
  close: () => void;
}

export const useMenuStore = create<MenuStore>((set) => ({
  open: false,
  x: 0,
  y: 0,
  items: [],
  show: (x, y, items) => set({ open: true, x, y, items }),
  close: () => set({ open: false, items: [] }),
}));

const MenuList: React.FC<{
  items: MenuItem[];
  anchorX: number;
  anchorY: number;
  parentRect?: DOMRect;
  onClose: () => void;
}> = ({ items, anchorX, anchorY, parentRect, onClose }) => {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number }>({ left: anchorX, top: anchorY });
  const [subIdx, setSubIdx] = useState<number | null>(null);
  const [subRect, setSubRect] = useState<DOMRect | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const rect = el.getBoundingClientRect();
    let left = anchorX;
    let top = anchorY;

    if (parentRect) {
      // Submenu opens to the right, flips to left if overflowing right edge
      left = parentRect.right + 2;
      if (left + rect.width > vw - 6) {
        left = Math.max(6, parentRect.left - rect.width - 2);
      }
      top = parentRect.top - 4;
    } else if (left + rect.width > vw - 6) {
      left = Math.max(6, vw - rect.width - 6);
    }

    if (top + rect.height > vh - 6) {
      top = Math.max(6, vh - rect.height - 6);
    }
    setPos({ left: Math.max(6, left), top: Math.max(6, top) });
  }, [anchorX, anchorY, items, parentRect]);

  return (
    <div
      ref={ref}
      className="winc-menu"
      style={{ left: pos.left, top: pos.top }}
      role="menu"
      onContextMenu={(e) => e.preventDefault()}
    >
      {items.map((item, idx) => {
        if (item.separator) {
          return <div key={`sep-${idx}`} className="winc-menu-sep" />;
        }
        const hasChildren = Boolean(item.children && item.children.length > 0);
        return (
          <div
            key={`${item.label}-${idx}`}
            className="winc-menu-entry"
            onMouseEnter={(e) => {
              if (hasChildren && !item.disabled) {
                setSubIdx(idx);
                setSubRect(e.currentTarget.getBoundingClientRect());
              } else {
                setSubIdx(null);
                setSubRect(null);
              }
            }}
          >
            <button
              type="button"
              className={`winc-menu-item${item.danger ? " danger" : ""}${subIdx === idx ? " active" : ""}`}
              disabled={item.disabled}
              onClick={() => {
                if (hasChildren) return;
                onClose();
                item.onClick?.();
              }}
            >
              <span className="winc-menu-label">{item.label}</span>
              {item.shortcut && <span className="winc-menu-shortcut">{item.shortcut}</span>}
              {hasChildren && <IconChevron size={11} dir="right" color="var(--text-dim)" />}
            </button>
            {hasChildren && subIdx === idx && subRect && item.children && (
              <MenuList
                items={item.children}
                anchorX={subRect.right + 2}
                anchorY={subRect.top}
                parentRect={subRect}
                onClose={onClose}
              />
            )}
          </div>
        );
      })}
    </div>
  );
};

export const ContextMenu: React.FC = () => {
  const { open, x, y, items, close } = useMenuStore();
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", close);
    };
  }, [open, close]);

  if (!open) return null;

  return (
    <div ref={rootRef} className="winc-menu-root">
      <MenuList items={items} anchorX={x} anchorY={y} onClose={close} />
    </div>
  );
};
