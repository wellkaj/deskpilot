import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { useEffect, useRef } from "react";

type Props = {
  /** Y values, newest last. X is derived from the timestamp when provided. */
  data: number[];
  timestamps?: number[];
  color: string;
  /** Fixed max Y (e.g. 100 for percent). When omitted, auto-scales. */
  maxY?: number;
  /** Minimum auto-scale upper bound so small values don't fill the chart. */
  minMaxY?: number;
  format: (v: number) => string;
  height?: number;
  label: string;
};

/**
 * Thin imperative wrapper around uPlot. Updates go through setData so the
 * chart never triggers a React re-render.
 */
export function Sparkline({
  data,
  timestamps,
  color,
  maxY,
  minMaxY,
  format,
  height = 130,
  label,
}: Props) {
  const hostRef = useRef<HTMLDivElement>(null);
  const plotRef = useRef<uPlot | null>(null);
  const sizeRef = useRef({ w: 0, h: height });

  // Create the plot once.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const width = Math.max(120, host.clientWidth || 300);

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
        x: { time: false },
        y: { range: (_u, _min, max) => [0, maxY ?? Math.max(minMaxY ?? 1, max * 1.15)] },
      },
      axes: [
        { show: false, size: 0 },
        {
          show: false,
          size: 0,
          values: (_u, vals) => vals.map(format),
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

    const xs = (timestamps ?? data.map((_, i) => i)).slice(-data.length);
    const plot = new uPlot(
      opts,
      [xs, data] as unknown as uPlot.AlignedData,
      host,
    );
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [height, color, label, maxY, minMaxY]);

  // Push new data.
  useEffect(() => {
    const plot = plotRef.current;
    if (!plot) return;
    const xs = (timestamps ?? data.map((_, i) => i)).slice(-data.length);
    plot.setData([xs, data] as unknown as uPlot.AlignedData);
  }, [data, timestamps]);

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

function hexAlpha(hex: string, a: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${a})`;
}
