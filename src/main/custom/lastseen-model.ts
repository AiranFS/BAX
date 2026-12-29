export type RGB = [number, number, number];
export type Rect = [number, number, number, number];
export type CaptureBackend = "dxgi" | "wgc";
export type InferenceBackend = "auto" | "cpu" | "directml";
export type Locale = "zh" | "en";

export interface Options {
  backend: CaptureBackend;
  inferenceBackend: InferenceBackend;
  targetFps: number;
  ttlSec: number;
  overrides: (RGB | null)[];
  exclusions: Rect[];
}

export interface TelemetrySample {
  capture_fps: number;
  overlay_fps: number;
  total_vision_ms: number;
  gpu_cs_ms: number;
  detect_ms: number;
  inference_ms: number;
  inference_backend: string;
}

export interface RuntimeStatus {
  running: boolean;
  focused: boolean;
  preset: string;
  backend: string;
  actual_backend: string;
  inference_backend: string;
  model: string;
  error: string;
  capture_fps: number;
  render_fps: number;
  markers: number;
  history: TelemetrySample[];
}

export interface Status {
  enabled: boolean;
  options: Options;
  gameColors: RGB[];
  source: "game" | "cached" | "default";
  exclusion: number[] | null;
  error: string | null;
  trayError: string | null;
  runtime: RuntimeStatus | null;
}

export interface PreviewFrame {
  frame: number;
  width: number;
  height: number;
  image: string;
  detections: Rect[];
  minimap: Rect | null;
  bax: Rect | null;
  exclusions: Rect[];
  hud: Rect[];
}

export type ControlAction =
  | "clear"
  | "refresh"
  | { enable: boolean }
  | { save: Options };


export const MAX_EXCLUSIONS = 16;

export function validRect(r: unknown): r is Rect {
  return Array.isArray(r) && r.length === 4 && r.every(n => Number.isFinite(n) && n >= 0 && n <= 1)
    && Math.fround(r[0]) < Math.fround(r[2]) && Math.fround(r[1]) < Math.fround(r[3]);
}

export function validList(rects: Rect[]) {
  return rects.length <= MAX_EXCLUSIONS && rects.every(validRect);
}

export function validPreview(p: PreviewFrame) {
  return p && Number.isSafeInteger(p.frame) && p.frame >= 0 && Number.isInteger(p.width) && p.width > 0
    && Number.isInteger(p.height) && p.height > 0 && typeof p.image === 'string'
    && /^data:image\/png;base64,.+/.test(p.image)
    && [p.minimap, p.bax].every(r => r === null || validRect(r))
    && [p.detections, p.hud, p.exclusions].every(list => Array.isArray(list) && list.every(validRect));
}

export interface Point { x: number; y: number }
export function dragRect(a: Point, b: Point): Rect {
  return [Math.min(a.x,b.x), Math.min(a.y,b.y), Math.max(a.x,b.x), Math.max(a.y,b.y)];
}

// 原图边缘向内平移采样窗，避免读入画布外的透明黑。
export function sample(ctx: Pick<CanvasRenderingContext2D, 'getImageData'>, width: number, height: number, p: Point): RGB {
  const w = Math.min(width, 3), h = Math.min(height, 3);
  const x = Math.max(0, Math.min(width - w, Math.floor(p.x * width) - 1));
  const y = Math.max(0, Math.min(height - h, Math.floor(p.y * height) - 1));
  const { data } = ctx.getImageData(x, y, w, h);
  function median(channel: number) {
    const values = Array.from({ length: w * h }, (_, i) => data[i * 4 + channel]).sort((a,b) => a - b);
    return Math.round((values[Math.floor((values.length - 1) / 2)] + values[Math.floor(values.length / 2)]) / 2);
  }
  return [median(0), median(1), median(2)];
}

type Metric = Exclude<keyof TelemetrySample, 'inference_backend'>;
export function track(rows: TelemetrySample[], keys: Metric[], reference: number) {
  const series = keys.map(key => ({ key, values: rows.map(row => Number.isFinite(row[key]) ? Math.max(0, row[key]) : 0) }));
  const max = Math.ceil(Math.max(reference, ...series.flatMap(s => s.values)) * 1.15);
  const y = (value: number) => 96 - value / max * 90;
  return { reference, refY: y(reference), max, lines: series.map(({ key, values }) => ({
    key, latest: values.at(-1), points: values.map((value, i) =>
      [values.length === 1 ? 600 : i * 600 / (values.length - 1), y(value)].join(',')).join(' '),
  })) };
}
