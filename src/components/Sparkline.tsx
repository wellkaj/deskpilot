import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { useEffect, useRef } from "react";

type Props = {
  /** Y values, newest last. X is derived from the timestamp when provided. */
  data: number[];
  /** Unix-ms timestamps matching `data`. When omitted, X is the sample index. */
  timestamps?: number[];
  color: string;
  /** Fixed max Y (e.g. 100 for percent). When omitted, auto-scales. */
  maxY?: number;
  /** Minimum auto-scale upper bound so small values don't fill the chart. */
  minMaxY?: number;
  /** Formats Y values and Y-axis ticks. */
  format: (v: number) => string;
  height?: number;
  label: string;
};

const AXIS_COLOR = "#8b95a8";
/** Visible time span of the X axis, in seconds (5 minutes). */
const HISTORY_WINDOW_S = 300;
const GRID_COLOR = "rgba(139, 149, 168, 0.14)";

/**
 * Thin imperative wrapper around uPlot with visible X/Y axes. Updates go
 * through setData so the chart never triggers a React re-render.
 */
export function Sparkline({
  data,
  timestamps,
  color,
  maxY,
  minMaxY,
  format,
  height = 150,
  label,
}: Props) {
  const hostRef = useRef<HTMLDivElement>(null);
  const plotRef = useRef<uPlot | null>(null);
  const sizeRef = useRef({ w: 0, h: height });
  const hasTimeRef = useRef(Boolean(timestamps && timestamps.length > 0));
  const hasTime = Boolean(timestamps && timestamps.length > 0);

  // Create the plot once per structural change.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const width = Math.max(160, host.clientWidth || 300);
    hasTimeRef.current = hasTime;

    const opts: uPlot.Options = {
      width,
      height,
      legend: { show: false },
      cursor: {
        show: true,
        drag: { x: false, y: false, setScale: false },
        points: { show: false },
      },
      scales: {
        x: {
          time: hasTimeRef.current,
          // Keep the latest ~5 minutes in view regardless of sampling rate,
          // and anchor the right edge to the newest sample.
          range: (u, _min, max) => {
            if (!hasTimeRef.current) return [0, Math.max(1, max)];
            // Until the window is full, grow the axis from the first sample.
            const first = u.data[0]?.length ? (u.data[0][0] as number) : max;
            return [Math.max(first, max - HISTORY_WINDOW_S), max];
          },
        },
        y: { range: (_u, _min, max) => [0, maxY ?? Math.max(minMaxY ?? 1, max * 1.15)] },
      },
      axes: [
        {
          // X axis: clock time (HH:MM:SS) when timestamps are available,
          // otherwise relative seconds.
          stroke: AXIS_COLOR,
          font: "11px 'Segoe UI', 'Microsoft YaHei UI', sans-serif",
          size: 30,
          grid: { stroke: GRID_COLOR, width: 1 },
          ticks: { stroke: GRID_COLOR, width: 1, size: 4 },
          values: (_u, splits) =>
            hasTimeRef.current
              ? splits.map((s) =>
                  new Date(s * 1000).toLocaleTimeString("zh-CN", {
                    hour12: false,
                    hour: "2-digit",
                    minute: "2-digit",
                    second: "2-digit",
                  }),
                )
              : splits.map((s) => `${s.toFixed(0)}s`),
        },
        {
          // Y axis: formatted values (percent / byte rate).
          stroke: AXIS_COLOR,
          font: "11px 'Segoe UI', 'Microsoft YaHei UI', sans-serif",
          size: 76,
          grid: { stroke: GRID_COLOR, width: 1 },
          ticks: { stroke: GRID_COLOR, width: 1, size: 4 },
          values: (_u, splits) => splits.map((v) => format(v)),
        },
      ],
      series: [
        { label: "t", value: (_u, v) => v },
        {
          label,
          stroke: color,
          width: 1.6,
          fill: hexAlpha(color, 0.14),
          points: { show: false },
          value: (_u, v) => (v == null ? "-" : format(v)),
        },
      ],
    };

    const xs = xValues(data, timestamps, hasTimeRef.current);
    const plot = new uPlot(opts, [xs, data] as unknown as uPlot.AlignedData, host);
    plotRef.current = plot;

    const ro = new ResizeObserver(() => {
      const w = host.clientWidth;
      if (!w || !plotRef.current) return;
      if (Math.abs(w - sizeRef.current.w) < 2) return;
      sizeRef.current = { w, h: height };
      plotRef.current.setSize({ width: w, height });
    });
    ro.observe(host);
    sizeRef.current = { w: host.clientWidth, h: height };

    return () => {
      ro.disconnect();
      plot.destroy();
      plotRef.current = null;
    };
    // Recreate when the X-axis mode changes (index -> clock time), otherwise
    // the scale stays `time: false` while timestamps are being fed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [height, color, label, maxY, minMaxY, hasTime]);

  // Push new data. When the first timestamp arrives the creation effect
  // above re-runs (hasTime flips to true) and this effect feeds it the
  // initial series as well.
  useEffect(() => {
    const plot = plotRef.current;
    if (!plot) return;
    const xs = xValues(data, timestamps, hasTimeRef.current);
    plot.setData([xs, data] as unknown as uPlot.AlignedData);
  }, [data, timestamps, hasTime]);

  return (
    <div
      ref={hostRef}
      className="w-full"
      style={{ height }}
      role="img"
      aria-label={label}
    />
  );
}

/** uPlot expects X values in seconds; timestamps are unix milliseconds. */
function xValues(data: number[], timestamps: number[] | undefined, useTime: boolean): number[] {
  if (useTime && timestamps && timestamps.length) {
    return timestamps.slice(-data.length).map((t) => t / 1000);
  }
  return data.map((_, i) => i);
}

function hexAlpha(hex: string, a: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${a})`;
}
