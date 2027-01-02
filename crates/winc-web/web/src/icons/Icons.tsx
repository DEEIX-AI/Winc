import React from "react";
import { fileKind } from "../generated/fileKinds";

export interface IconProps {
  size?: number;
  className?: string;
  color?: string;
  strokeWidth?: number;
  style?: React.CSSProperties;
}

const Base: React.FC<IconProps & { viewBox?: string; children: React.ReactNode }> = ({
  size = 16,
  className,
  color = "currentColor",
  strokeWidth = 1.25,
  viewBox = "0 0 16 16",
  style,
  children,
}) => (
  <svg
    width={size}
    height={size}
    viewBox={viewBox}
    fill="none"
    stroke={color}
    strokeWidth={strokeWidth}
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className ? `winc-icon ${className}` : "winc-icon"}
    style={{ flex: "none", ...style }}
    aria-hidden="true"
  >
    {children}
  </svg>
);

export const IconSidebar: React.FC<IconProps & { open?: boolean }> = ({ open = true, ...p }) => (
  <Base {...p}>
    <rect x="2" y="2.75" width="12" height="10.5" rx="2" />
    <line x1="6" y1="2.75" x2="6" y2="13.25" />
    {open && <rect x="3.2" y="4.2" width="1.6" height="7.6" rx="0.6" fill="currentColor" stroke="none" opacity="0.55" />}
  </Base>
);

export const IconFiles: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M5.25 2.75H3.9a.9.9 0 0 0-.9.9v7.6a.9.9 0 0 0 .9.9h1.35" />
    <rect x="5.25" y="2.25" width="7.75" height="10.75" rx="1.2" />
    <path d="M7.5 5.75h3.25M7.5 8.25h3.25M7.5 10.75h2" />
  </Base>
);

export const IconSearch: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="7.1" cy="7.1" r="4.35" />
    <path d="m10.4 10.4 3.1 3.1" />
  </Base>
);

export const IconGit: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="4.75" cy="4" r="1.5" />
    <circle cx="4.75" cy="12" r="1.5" />
    <circle cx="11.25" cy="6" r="1.5" />
    <path d="M4.75 5.5v5" />
    <path d="M11.25 7.5c0 2.5-6.5 1-6.5 3" />
  </Base>
);

export const IconBranch: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="5" cy="3.75" r="1.45" />
    <circle cx="5" cy="12.25" r="1.45" />
    <circle cx="11.25" cy="5.25" r="1.45" />
    <path d="M5 5.2v5.6" />
    <path d="M11.25 6.7c0 2.8-6.25 1.3-6.25 4.1" />
  </Base>
);

export const IconTag: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8.5 2.5H4a1.5 1.5 0 0 0-1.5 1.5v4.5l6.1 6.1a1.4 1.4 0 0 0 2 0l4-4a1.4 1.4 0 0 0 0-2Z" />
    <circle cx="5.75" cy="5.75" r="0.9" fill="currentColor" stroke="none" />
  </Base>
);

export const IconRemote: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.5 11.75h7.25a2.5 2.5 0 0 0 .3-4.98A3.5 3.5 0 0 0 5.3 5.9a2.8 2.8 0 0 0-.8 5.85Z" />
  </Base>
);

export const IconCommit: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="2.2" />
    <path d="M2 8h3.8M10.2 8H14" />
  </Base>
);

export const IconChevron: React.FC<IconProps & { dir?: "right" | "down" | "left" | "up" }> = ({
  dir = "right",
  strokeWidth = 1.2,
  style,
  ...p
}) => {
  const deg = dir === "down" ? 90 : dir === "left" ? 180 : dir === "up" ? -90 : 0;
  return (
    <Base
      {...p}
      strokeWidth={strokeWidth}
      style={{ transform: deg ? `rotate(${deg}deg)` : undefined, transition: "transform 120ms ease", ...style }}
    >
      <path d="m6.25 4.25 3.75 3.75-3.75 3.75" />
    </Base>
  );
};

export const IconArrowLeft: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M12.5 8H3.75M7.25 4.5 3.75 8l3.5 3.5" />
  </Base>
);

export const IconArrowRight: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3.5 8h8.75M8.75 4.5l3.5 3.5-3.5 3.5" />
  </Base>
);

export const IconPlus: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8 3.25v9.5M3.25 8h9.5" />
  </Base>
);

export const IconClose: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="m4.5 4.5 7 7M11.5 4.5l-7 7" />
  </Base>
);

export const IconCheck: React.FC<IconProps> = ({ strokeWidth = 1.5, ...p }) => (
  <Base {...p} strokeWidth={strokeWidth}>
    <path d="m3.5 8.5 3 3 6-6.5" />
  </Base>
);

export const IconMore: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="4" cy="8" r="0.95" fill="currentColor" stroke="none" />
    <circle cx="8" cy="8" r="0.95" fill="currentColor" stroke="none" />
    <circle cx="12" cy="8" r="0.95" fill="currentColor" stroke="none" />
  </Base>
);

export const IconFile: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.25 2.25h4.8l2.7 2.7v8.05a.75.75 0 0 1-.75.75H4.25a.75.75 0 0 1-.75-.75V3a.75.75 0 0 1 .75-.75Z" />
    <path d="M9 2.25V5h2.75" />
  </Base>
);

export const IconFilePlus: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.25 2.25h4.8l2.7 2.7v8.05a.75.75 0 0 1-.75.75H4.25a.75.75 0 0 1-.75-.75V3a.75.75 0 0 1 .75-.75Z" />
    <path d="M9 2.25V5h2.75" />
    <path d="M7.62 7.5v3.25M6 9.12h3.25" />
  </Base>
);

export const IconFolder: React.FC<IconProps & { open?: boolean }> = ({ open = false, ...p }) => (
  <Base {...p}>
    {open ? (
      <>
        <path d="M2.25 5a1 1 0 0 1 1-1h2.7l1.2 1.4h4.85a1 1 0 0 1 1 1V8" />
        <path d="M2.25 12.25V5.2M2.25 12.25l1.35-4.3a.9.9 0 0 1 .86-.63h8.8a.65.65 0 0 1 .62.84l-1.15 3.65a.9.9 0 0 1-.86.64H2.75a.5.5 0 0 1-.5-.2Z" />
      </>
    ) : (
      <path d="M2.25 4.4a1 1 0 0 1 1-1h2.7l1.2 1.45h5.6a1 1 0 0 1 1 1v5.9a1 1 0 0 1-1 1h-9.5a1 1 0 0 1-1-1Z" />
    )}
  </Base>
);

export const IconFolderPlus: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M2.25 4.4a1 1 0 0 1 1-1h2.7l1.2 1.45h5.6a1 1 0 0 1 1 1v5.9a1 1 0 0 1-1 1h-9.5a1 1 0 0 1-1-1Z" />
    <path d="M8 7.25v3.25M6.38 8.88h3.25" />
  </Base>
);

export const IconRefresh: React.FC<IconProps & { spin?: boolean }> = ({ spin, className, ...p }) => (
  <Base {...p} className={spin ? `winc-spin ${className ?? ""}` : className}>
    <path d="M12.75 7.75a4.75 4.75 0 1 1-1.35-3.3" />
    <path d="M12.9 2.4v2.65h-2.65" />
  </Base>
);

export const IconCollapseAll: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M5 2.75h6" />
    <rect x="2.75" y="5" width="10.5" height="8.5" rx="1.6" />
    <path d="M5.75 9.25h4.5" />
  </Base>
);

export const IconExpandAll: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M5 2.75h6" />
    <rect x="2.75" y="5" width="10.5" height="8.5" rx="1.6" />
    <path d="M5.75 9.25h4.5M8 7v4.5" />
  </Base>
);

export const IconLocate: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="5" />
    <path d="M8 3v2.1M8 10.9V13M3 8h2.1M10.9 8H13" />
  </Base>
);

export const IconGotoFile: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.5 2.5h4.5l2.5 2.5v8a.75.75 0 0 1-.75.75h-6.25a.75.75 0 0 1-.75-.75v-9.75a.75.75 0 0 1 .75-.75Z" />
    <path d="M6.25 7h3.5M6.25 9.5h2.5" />
  </Base>
);

export const IconSettings: React.FC<IconProps> = (p) => (
  <Base {...p} viewBox="0 0 24 24" strokeWidth={1.9}>
    <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
    <circle cx="12" cy="12" r="3" />
  </Base>
);

export const IconLock: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="3.25" y="7" width="9.5" height="6.5" rx="1.6" />
    <path d="M5.25 7V5a2.75 2.75 0 0 1 5.5 0v2M8 9.6v1.6" />
  </Base>
);

export const IconUnlock: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="3.25" y="7" width="9.5" height="6.5" rx="1.6" />
    <path d="M5.25 7V5a2.75 2.75 0 0 1 5.1-1.45M8 9.6v1.6" />
  </Base>
);

export const IconRemoteBox: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="2.5" y="2.75" width="11" height="4.25" rx="1.2" />
    <rect x="2.5" y="9" width="11" height="4.25" rx="1.2" />
    <path d="M5 4.9h.01M5 11.1h.01M7.5 4.9h3.5M7.5 11.1h3.5" />
  </Base>
);

export const IconWorktree: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="2.25" y="2.5" width="4.5" height="4.5" rx="1" />
    <rect x="9.25" y="9" width="4.5" height="4.5" rx="1" />
    <path d="M4.5 7v2.75a1.5 1.5 0 0 0 1.5 1.5h3.25" />
  </Base>
);

export const IconSliders: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M2.5 5.25h4M10 5.25h3.5M2.5 10.75h6.5M12.5 10.75h1" />
    <circle cx="8.25" cy="5.25" r="1.6" />
    <circle cx="10.75" cy="10.75" r="1.6" />
  </Base>
);

export const IconContrast: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="5.5" />
    <path d="M8 2.5a5.5 5.5 0 0 0 0 11Z" fill="currentColor" stroke="none" />
  </Base>
);

export const IconCode: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="m5.25 5-3 3 3 3M10.75 5l3 3-3 3M9.1 3.75 6.9 12.25" />
  </Base>
);

export const IconMarkdown: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="1.75" y="3.5" width="12.5" height="9" rx="1.6" />
    <path d="M4.2 10V6l1.75 2 1.75-2v4M11.3 6v4M9.8 8.6l1.5 1.5 1.5-1.5" />
  </Base>
);

export const IconFormat: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M2.5 4h11M5 7h8.5M5 10h6.5M2.5 13h8" />
  </Base>
);

export const IconCpu: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="4" y="4" width="8" height="8" rx="1.4" />
    <rect x="6.5" y="6.5" width="3" height="3" rx="0.5" />
    <path d="M6 2v2M10 2v2M6 12v2M10 12v2M2 6h2M2 10h2M12 6h2M12 10h2" />
  </Base>
);

export const IconPackage: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8 2.25 13.25 5.2v5.6L8 13.75 2.75 10.8V5.2Z" />
    <path d="m2.75 5.2 5.25 2.9 5.25-2.9M8 8.1v5.65" />
  </Base>
);

export const IconBug: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="5" y="5" width="6" height="7.5" rx="3" />
    <path d="M6.25 5V3.75a1.75 1.75 0 0 1 3.5 0V5M2.5 8.5H5M11 8.5h2.5M3.2 5.5l1.9 1.2M12.8 5.5l-1.9 1.2M3.2 12l1.9-1.2M12.8 12l-1.9-1.2" />
  </Base>
);

export const IconModules: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" />
    <rect x="9" y="2.5" width="4.5" height="4.5" rx="1" />
    <rect x="2.5" y="9" width="4.5" height="4.5" rx="1" />
    <rect x="9" y="9" width="4.5" height="4.5" rx="1" />
  </Base>
);

export const IconKeyboard: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="1.75" y="3.5" width="12.5" height="9" rx="1.6" />
    <path d="M4.25 6.25h.01M6.75 6.25h.01M9.25 6.25h.01M11.75 6.25h.01M4.25 8.5h.01M6.75 8.5h.01M9.25 8.5h.01M11.75 8.5h.01M5 10.6h6" />
  </Base>
);

export const IconInfo: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="5.5" />
    <path d="M8 7.4v3.4M8 5.1h.01" />
  </Base>
);

export const IconBookmark: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.25 2.75h7.5v11L8 11.25l-3.75 2.5Z" />
  </Base>
);

export const IconPin: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M5.5 2.75h5l-.6 4.1 2.1 2.15v1H4V9l2.1-2.15ZM8 10v3.75" />
  </Base>
);

export const IconTerminal: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="2" y="3" width="12" height="10" rx="2" />
    <path d="m4.75 6.25 2 1.75-2 1.75M8 10h3.25" />
  </Base>
);

export const IconSplit: React.FC<IconProps & { vertical?: boolean }> = ({ vertical = true, ...p }) => (
  <Base {...p}>
    <rect x="2.25" y="2.75" width="11.5" height="10.5" rx="1.8" />
    {vertical ? <line x1="8" y1="2.75" x2="8" y2="13.25" /> : <line x1="2.25" y1="8" x2="13.75" y2="8" />}
  </Base>
);

export const IconExpand: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M9.5 2.75h3.75V6.5M6.5 13.25H2.75V9.5M13.25 2.75 9.1 6.9M2.75 13.25 6.9 9.1" />
  </Base>
);

export const IconShrink: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M13 6.5H9.5V3M3 9.5h3.5V13M9.5 6.5l3.75-3.75M6.5 9.5l-3.75 3.75" />
  </Base>
);

export const IconExternal: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M7 3.25H3.75a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V9" />
    <path d="M9.5 2.75h3.75V6.5M13.25 2.75 7.5 8.5" />
  </Base>
);

export const IconDownload: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8 2.75v7.5M5 7.25l3 3 3-3M3.25 12.75h9.5" />
  </Base>
);

export const IconUpload: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8 10.5V3M5 6l3-3 3 3M3.25 12.75h9.5" />
  </Base>
);

export const IconCompare: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3.5 5.25h6.75M8 3l2.25 2.25L8 7.5M12.5 10.75H5.75M8 8.5l-2.25 2.25L8 13" />
  </Base>
);

export const IconDetailsPanel: React.FC<IconProps & { open?: boolean }> = ({ open = true, ...p }) => (
  <Base {...p}>
    <rect x="2" y="2.75" width="12" height="10.5" rx="2" />
    <line x1="10" y1="2.75" x2="10" y2="13.25" />
    {open && <rect x="10.8" y="4.2" width="1.6" height="7.6" rx="0.6" fill="currentColor" stroke="none" opacity="0.55" />}
  </Base>
);

export const IconBottomPanel: React.FC<IconProps & { open?: boolean }> = ({ open = true, ...p }) => (
  <Base {...p}>
    <rect x="2" y="2.75" width="12" height="10.5" rx="2" />
    <line x1="2" y1="9.75" x2="14" y2="9.75" />
    {open && <rect x="3.5" y="10.6" width="9" height="1.5" rx="0.5" fill="currentColor" stroke="none" opacity="0.55" />}
  </Base>
);

export const IconCopy: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <rect x="5.25" y="5.25" width="7.5" height="8" rx="1.4" />
    <path d="M3.75 10.75H3.5a1 1 0 0 1-1-1V3.5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v.25" />
  </Base>
);

export const IconList: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3 4.5h10M3 8h10M3 11.5h10" />
  </Base>
);

export const IconTree: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3 3.75h5M5.5 7.5h7.5M5.5 11.25h7.5M3 5.5v5.75M3 7.5h2M3 11.25h2" />
  </Base>
);

export const IconTrash: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3.25 4.25h9.5M6 4.25V2.9a.65.65 0 0 1 .65-.65h2.7a.65.65 0 0 1 .65.65v1.35M4.5 4.25l.65 8.5a1 1 0 0 0 1 .9h3.7a1 1 0 0 0 1-.9l.65-8.5" />
  </Base>
);

export const IconEdit: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M3 13h10M4.5 10.5l6.8-6.8 1.6 1.6-6.8 6.8H4.5v-1.6Z" />
  </Base>
);

export const IconUndo: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.25 6.25h5.5a3 3 0 1 1 0 6h-2.5M6.5 3.75 3.75 6.25l2.75 2.5" />
  </Base>
);

export const IconSun: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="2.75" />
    <path d="M8 2v1.3M8 12.7V14M2 8h1.3M12.7 8H14M3.75 3.75l.9.9M11.35 11.35l.9.9M12.25 3.75l-.9.9M4.65 11.35l-.9.9" />
  </Base>
);

export const IconMoon: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M12.5 9.8A5 5 0 0 1 6.2 3.5a5.25 5.25 0 1 0 6.3 6.3Z" />
  </Base>
);

export const IconBell: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M4.25 10.75V7a3.75 3.75 0 0 1 7.5 0v3.75l1.25 1.5H3l1.25-1.5Z" />
    <path d="M6.75 13.75a1.25 1.25 0 0 0 2.5 0" />
  </Base>
);

export const IconHistory: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M2.75 8a5.25 5.25 0 1 0 1.4-3.55" />
    <path d="M2.75 3v2.5h2.5M8 5.25V8l2 1.25" />
  </Base>
);

export const IconEye: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M2 8s2.4-4 6-4 6 4 6 4-2.4 4-6 4-6-4-6-4Z" />
    <circle cx="8" cy="8" r="1.75" />
  </Base>
);

export const IconWarn: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <path d="M8 2.5 13.5 12.75h-11Z" />
    <path d="M8 6.5v3M8 11.1h.01" />
  </Base>
);

export const IconError: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="5.5" />
    <path d="m6 6 4 4M10 6l-4 4" />
  </Base>
);

export const IconGlobe: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="8" cy="8" r="5.5" />
    <path d="M2.5 8h11M8 2.5c1.8 1.9 1.8 9.1 0 11M8 2.5c-1.8 1.9-1.8 9.1 0 11" />
  </Base>
);

export const IconCherry: React.FC<IconProps> = (p) => (
  <Base {...p}>
    <circle cx="5.25" cy="11.25" r="2" />
    <circle cx="10.75" cy="10.75" r="2" />
    <path d="M5.75 9.3C6.5 6.2 8.25 4.2 10.5 3.2M10.25 8.8c-.4-2.2-.8-4.2.25-5.6M8.5 4.4c1-.3 2.5-.2 3.2.8" />
  </Base>
);

export const IconStar: React.FC<IconProps & { filled?: boolean }> = ({ filled, ...p }) => (
  <Base {...p}>
    <path
      d="m8 2.5 1.7 3.45 3.8.55-2.75 2.7.65 3.8L8 11.2l-3.4 1.8.65-3.8-2.75-2.7 3.8-.55Z"
      fill={filled ? "currentColor" : "none"}
    />
  </Base>
);

/** 12×15 Winc-style file icon using exact colors & glyphs synced from crates/winc-theme/src/kinds.rs */
export const FileIcon: React.FC<{ name: string; dark: boolean; dim?: boolean; size?: number }> = ({
  name,
  dark,
  dim = false,
  size = 14,
}) => {
  const [glyph, darkColor, lightColor, label] = fileKind(name);
  const color = dim ? "var(--text-dim)" : dark ? darkColor : lightColor;
  const sw = 1.3;

  if (glyph === "Letters" && label) {
    const fontSize = label.length >= 3 ? 6.2 : label.length === 2 ? 7.6 : 9;
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 16 16"
        style={{ flex: "none" }}
        aria-hidden="true"
      >
        <text
          x="8"
          y="11.4"
          textAnchor="middle"
          fill={color}
          fontFamily="var(--font-mono)"
          fontWeight="700"
          fontSize={fontSize}
          letterSpacing="-0.3"
        >
          {label}
        </text>
      </svg>
    );
  }

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke={color}
      strokeWidth={sw}
      strokeLinecap="round"
      strokeLinejoin="round"
      style={{ flex: "none" }}
      aria-hidden="true"
    >
      {glyph === "Markdown" && (
        <path d="M5.6 3.5 4.4 12.5M11.4 3.5l-1.2 9M3 6.25h10M2.5 9.75h10" />
      )}
      {glyph === "Json" && (
        <path d="M6.2 3.2c-1.3 0-1.6.7-1.6 1.8v1.5c0 .9-.5 1.5-1.35 1.5.85 0 1.35.6 1.35 1.5V11c0 1.1.3 1.8 1.6 1.8M9.8 3.2c1.3 0 1.6.7 1.6 1.8v1.5c0 .9.5 1.5 1.35 1.5-.85 0-1.35.6-1.35 1.5V11c0 1.1-.3 1.8-1.6 1.8" />
      )}
      {glyph === "Config" && (
        <>
          <circle cx="8" cy="8" r="2.2" />
          <path d="M8 2.6v1.3M8 12.1v1.3M2.6 8h1.3M12.1 8h1.3M4.2 4.2l.95.95M10.85 10.85l.95.95M11.8 4.2l-.95.95M5.15 10.85l-.95.95" />
        </>
      )}
      {glyph === "Docker" && (
        <>
          <rect x="2.6" y="8" width="10.8" height="4.2" rx="0.9" />
          <rect x="4.5" y="4.5" width="3" height="3" rx="0.4" />
          <rect x="8.2" y="4.5" width="3" height="3" rx="0.4" />
        </>
      )}
      {glyph === "Git" && (
        <>
          <circle cx="4.8" cy="4.2" r="1.4" />
          <circle cx="4.8" cy="11.8" r="1.4" />
          <circle cx="11.2" cy="6.2" r="1.4" />
          <path d="M4.8 5.6v4.8M11.2 7.6c0 2.3-6.4 1-6.4 2.8" />
        </>
      )}
      {glyph === "Lock" && (
        <>
          <rect x="3.5" y="7.2" width="9" height="6" rx="1.4" />
          <path d="M5.5 7.2V5.2a2.5 2.5 0 0 1 5 0v2" />
        </>
      )}
      {glyph === "Key" && (
        <>
          <circle cx="5.5" cy="8" r="2.5" />
          <path d="M8 8h5.2M11 8v2.2M12.8 8v1.6" />
        </>
      )}
      {glyph === "Package" && (
        <>
          <path d="M8 2.4 13 5.2v5.6L8 13.6 3 10.8V5.2Z" />
          <path d="m3 5.2 5 2.8 5-2.8M8 8v5.6" />
        </>
      )}
      {glyph === "Shell" && <path d="m3.5 5 3 3-3 3M8.2 11h4.3" />}
      {glyph === "Image" && (
        <>
          <rect x="2.5" y="3.2" width="11" height="9.6" rx="1.5" />
          <circle cx="5.6" cy="6.2" r="1" fill={color} stroke="none" />
          <path d="m3.2 11.4 3.2-3.1 2.2 2.1 2.2-2.4 2.2 2.8" />
        </>
      )}
      {glyph === "Table" && (
        <>
          <rect x="2.6" y="3.2" width="10.8" height="9.6" rx="1.2" />
          <path d="M2.6 6.4h10.8M2.6 9.6h10.8M6.6 6.4v6.4" />
        </>
      )}
      {glyph === "Database" && (
        <>
          <ellipse cx="8" cy="4.4" rx="4.5" ry="1.8" />
          <path d="M3.5 4.4v7.2c0 1 2 1.8 4.5 1.8s4.5-.8 4.5-1.8V4.4M3.5 8c0 1 2 1.8 4.5 1.8s4.5-.8 4.5-1.8" />
        </>
      )}
      {glyph === "Archive" && (
        <>
          <rect x="3.2" y="2.8" width="9.6" height="10.4" rx="1.4" />
          <path d="M8 2.8v10.4M6.6 5h1.4M8 7h1.4M6.6 9h1.4" />
        </>
      )}
      {glyph === "Audio" && (
        <>
          <path d="M6.2 11.2V4.4l6-1.4v6.8" />
          <circle cx="4.8" cy="11.4" r="1.5" />
          <circle cx="10.8" cy="10" r="1.5" />
        </>
      )}
      {glyph === "Video" && (
        <>
          <rect x="2.4" y="3.6" width="11.2" height="8.8" rx="1.6" />
          <path d="M6.8 6.1 10.2 8l-3.4 1.9Z" fill={color} stroke="none" />
        </>
      )}
      {glyph === "Font" && <path d="M4.2 12.6 8 3.2l3.8 9.4M5.4 9.6h5.2" />}
      {glyph === "License" && (
        <>
          <circle cx="8" cy="6.6" r="3.4" />
          <path d="M6.2 9.5 5 13.5l3-1.4 3 1.4-1.2-4" />
        </>
      )}
      {glyph === "Info" && (
        <>
          <circle cx="8" cy="8" r="5.2" />
          <path d="M8 7.2v3.6M8 5h.01" />
        </>
      )}
      {glyph === "Code" && <path d="m5.5 5-3 3 3 3M10.5 5l3 3-3 3" />}
      {glyph === "Data" && (
        <>
          <path d="M3.5 5.6h2.2M7.6 5.6h4.9M3.5 10.4h4M9.4 10.4h3.1" />
        </>
      )}
      {glyph === "Java" && (
        <>
          <path d="M3.8 7.5h6.6v3a2.6 2.6 0 0 1-2.6 2.6H6.4a2.6 2.6 0 0 1-2.6-2.6ZM10.4 8.2h1.3a1.4 1.4 0 0 1 0 2.8h-1.3M6 3.5c0 1-.8 1.2-.8 2.2M8.4 3.5c0 1-.8 1.2-.8 2.2" />
        </>
      )}
      {glyph === "Zig" && <path d="M3.2 4.5h9.6L4 11.5h8.8" />}
      {glyph === "Project" && (
        <>
          <rect x="2.5" y="5.5" width="8.5" height="7" rx="1.2" />
          <path d="M5 3.2h8v6.5" />
        </>
      )}
      {glyph === "Binary" && (
        <>
          <path d="M4.2 2.4h5l2.6 2.6v8.2a.6.6 0 0 1-.6.6H4.2a.6.6 0 0 1-.6-.6V3a.6.6 0 0 1 .6-.6Z" />
          <circle cx="6.4" cy="7.6" r="0.65" fill={color} stroke="none" />
          <circle cx="9.2" cy="7.6" r="0.65" fill={color} stroke="none" />
          <circle cx="6.4" cy="10.4" r="0.65" fill={color} stroke="none" />
          <circle cx="9.2" cy="10.4" r="0.65" fill={color} stroke="none" />
        </>
      )}
      {glyph === "Text" && (
        <>
          <path d="M4.2 2.4h5l2.6 2.6v8.2a.6.6 0 0 1-.6.6H4.2a.6.6 0 0 1-.6-.6V3a.6.6 0 0 1 .6-.6Z" />
          <path d="M5.6 7.5h4.4M5.6 10h3.2" />
        </>
      )}
      {glyph === "Plain" && (
        <>
          <path d="M4.2 2.4h5l2.6 2.6v8.2a.6.6 0 0 1-.6.6H4.2a.6.6 0 0 1-.6-.6V3a.6.6 0 0 1 .6-.6Z" />
          <path d="M9 2.4v2.6h2.8" />
        </>
      )}
    </svg>
  );
};
