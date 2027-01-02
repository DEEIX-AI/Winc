import React from "react";
import type { GraphRowDto, GraphSegment } from "../../types";

const LANE = 12;
const MAX_LANES = 10;
const LINE_W = 1.5;
const CORNER = 6;
const FADED_OPACITY = 0.5;

function laneX(lane: number): number {
  return Math.min(lane, MAX_LANES - 1) * LANE + LANE / 2;
}

function segmentPath(
  seg: GraphSegment,
  yTop: number,
  yBot: number,
  isUpper: boolean,
): string {
  const x1 = laneX(seg.from);
  const x2 = laneX(seg.to);
  if (seg.from === seg.to) {
    return `M ${x1} ${yTop} L ${x1} ${yBot}`;
  }
  const dir = x2 > x1 ? 1 : -1;
  const r = Math.min(CORNER, Math.abs(x2 - x1) / 2, Math.abs(yBot - yTop) / 2);
  if (isUpper) {
    // Starts vertical at (x1, yTop), curves toward x2 at bottom (yBot)
    return `M ${x1} ${yTop} L ${x1} ${yBot - r} Q ${x1} ${yBot} ${x1 + dir * r} ${yBot} L ${x2} ${yBot}`;
  }
  // Starts horizontal from x1 at yTop, curves vertical to (x2, yBot)
  return `M ${x1} ${yTop} L ${x2 - dir * r} ${yTop} Q ${x2} ${yTop} ${x2} ${yTop + r} L ${x2} ${yBot}`;
}

export const CommitGraphSvg: React.FC<{
  row: GraphRowDto;
  widthLanes: number;
  height: number;
  isHead: boolean;
  isMerge: boolean;
  selectedLine: number | null;
  laneColors: string[];
  bgColor: string;
}> = ({ row, widthLanes, height, isHead, isMerge, selectedLine, laneColors, bgColor }) => {
  const clamped = Math.max(1, Math.min(widthLanes, MAX_LANES));
  const svgW = clamped * LANE + 6;
  const mid = height / 2;
  const colorOf = (c: number) => laneColors[c % laneColors.length] ?? "#4767db";
  const opacityOf = (line: number) =>
    selectedLine !== null && line !== selectedLine ? FADED_OPACITY : 1;

  const up = row.up.filter((s) => s.from < MAX_LANES || s.to < MAX_LANES);
  const down = row.down.filter((s) => s.from < MAX_LANES || s.to < MAX_LANES);
  const cx = laneX(row.lane);
  const nodeColor = colorOf(row.color);
  const nodeOpacity = opacityOf(row.line);

  return (
    <svg
      width={svgW}
      height={height}
      viewBox={`0 0 ${svgW} ${height}`}
      className="git-commit-graph-cell"
      style={{ display: "block" }}
      aria-hidden="true"
    >
      {/* Faded lines first so highlighted line paints cleanly on top */}
      {[true, false].map((drawFaded) => (
        <React.Fragment key={drawFaded ? "fade" : "main"}>
          {up
            .filter((s) => (opacityOf(s.line) < 1) === drawFaded)
            .map((s, idx) => (
              <path
                key={`u-${idx}`}
                d={segmentPath(s, 0, mid, true)}
                fill="none"
                stroke={colorOf(s.color)}
                strokeWidth={LINE_W}
                strokeLinecap="round"
                strokeDasharray={s.skips ? "2.5 2.5" : undefined}
                opacity={opacityOf(s.line)}
              />
            ))}
          {down
            .filter((s) => (opacityOf(s.line) < 1) === drawFaded)
            .map((s, idx) => (
              <path
                key={`d-${idx}`}
                d={segmentPath(s, mid, height, false)}
                fill="none"
                stroke={colorOf(s.color)}
                strokeWidth={LINE_W}
                strokeLinecap="round"
                strokeDasharray={s.skips ? "2.5 2.5" : undefined}
                opacity={opacityOf(s.line)}
              />
            ))}
        </React.Fragment>
      ))}
      {isHead ? (
        <circle
          cx={cx}
          cy={mid}
          r={4}
          fill={bgColor}
          stroke={nodeColor}
          strokeWidth={2}
          opacity={nodeOpacity}
        />
      ) : isMerge ? (
        <circle
          cx={cx}
          cy={mid}
          r={3.2}
          fill={bgColor}
          stroke={nodeColor}
          strokeWidth={1.6}
          opacity={nodeOpacity}
        />
      ) : (
        <circle
          cx={cx}
          cy={mid}
          r={3.3}
          fill={nodeColor}
          opacity={nodeOpacity}
        />
      )}
    </svg>
  );
};
