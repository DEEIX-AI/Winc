import React from "react";
import {
  IconFile,
  IconFilePlus,
  IconFolder,
  IconGotoFile,
  IconSearch,
  IconSettings,
  IconSidebar,
} from "../../icons/Icons";
import { usePrefsStore } from "../../stores/prefsStore";
import { t } from "../../i18n/strings";

export const WelcomeView: React.FC<{
  onOpenFile: () => void;
  onOpenFolder: () => void;
  onNewFile: () => void;
  onQuickOpen: () => void;
  onFindInFiles: () => void;
  onToggleSidebar: () => void;
  onOpenSettings: () => void;
}> = (props) => {
  const locale = usePrefsStore((s) => s.prefs.locale);
  const items: { icon: React.ReactNode; label: string; shortcut?: string; action: () => void }[] = [
    { icon: <IconFile size={15} />, label: t(locale, "openFile"), action: props.onOpenFile },
    { icon: <IconFolder size={15} />, label: t(locale, "openFolder"), action: props.onOpenFolder },
    { icon: <IconFilePlus size={15} />, label: t(locale, "newFile"), shortcut: "Alt+Insert", action: props.onNewFile },
    { icon: <IconGotoFile size={15} />, label: t(locale, "goToFile"), shortcut: "Ctrl+Shift+N", action: props.onQuickOpen },
    { icon: <IconSearch size={15} />, label: t(locale, "findInFiles"), shortcut: "Ctrl+Shift+F", action: props.onFindInFiles },
    { icon: <IconSidebar size={15} />, label: t(locale, "toggleSidebar"), shortcut: "Ctrl+Shift+F12", action: props.onToggleSidebar },
    { icon: <IconSettings size={15} />, label: t(locale, "settings"), shortcut: "Ctrl+Alt+S", action: props.onOpenSettings },
  ];

  return (
    <div className="welcome-view">
      <div className="welcome-list">
        {items.map((item) => (
          <button key={item.label} type="button" className="welcome-row" onClick={item.action}>
            {item.icon}
            <span className="welcome-row-label">{item.label}</span>
            {item.shortcut && <kbd className="winc-keycap">{item.shortcut}</kbd>}
          </button>
        ))}
      </div>
    </div>
  );
};
