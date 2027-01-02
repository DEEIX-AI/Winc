import React from "react";
import { createPortal } from "react-dom";

export interface OverflowBandState {
  left: number;
  top: number;
  height: number;
  maxWidth: number;
  content: React.ReactNode;
  selected?: boolean;
  key: string;
}

/**
 * Renders Winc's floating cross-pane hover expansion band (matches commit_overflow / tree_overflow)
 * in a fixed body portal so it cleanly extends out of `.winc-island { overflow: hidden }` over the editor.
 */
export const HoverOverflowPortal: React.FC<{
  band: OverflowBandState | null;
  onMouseEnter: () => void;
  onMouseLeave: () => void;
}> = ({ band, onMouseEnter, onMouseLeave }) => {
  if (!band) return null;
  return createPortal(
    <div
      key={band.key}
      className={`winc-hover-overflow${band.selected ? " selected" : ""}`}
      style={{
        left: band.left,
        top: band.top,
        height: band.height,
        maxWidth: Math.max(120, Math.min(band.maxWidth, window.innerWidth - band.left - 8)),
      }}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      {band.content}
    </div>,
    document.body,
  );
};
