// @ts-self-types="./core.d.ts"
// Pure logic behind the public API: settings, validation, input checks and the private wasm ABI mapping.

export type ResizeFilter = "nearest" | "box" | "bilinear" | "catmull-rom" | "lanczos3";
export type Chroma = "420" | "444";
export type InputFormat = "gray" | "rgb" | "rgba" | "indexed";

/** Raw decoded samples (e.g. a PDF image XObject). Rows are padded to a byte boundary. */
export type RawInput =
  & { pixels: Uint8Array; width: number; height: number }
  & (
    | { format: "gray"; bits?: 1 | 2 | 4 | 8 }
    | { format: "rgb" | "rgba"; bits?: 8 }
    /** `palette`: RGB triplets. Out-of-range indices clamp to the last entry. */
    | { format: "indexed"; bits?: 1 | 2 | 4 | 8; palette: Uint8Array }
  );

/** An encoded JPEG or PNG, or raw samples. */
export type Input = Uint8Array | RawInput;

export type JpegResult = {
  bytes: Uint8Array;
  width: number;
  height: number;
  /** 1 = gray, 3 = colour. Gray input stays 1 channel even without `grayscale()`. */
  channels: 1 | 3;
};

export type ImageErrorCode = "invalid-option" | "invalid-input" | "unsupported-format" | "internal";

export class ImageError extends Error {
  override name = "ImageError";
  constructor(readonly code: ImageErrorCode, message: string, options?: { cause?: unknown }) {
    super(message, options);
  }
}

export type FilterSettings =
  | { kind: "none" }
  | { kind: "median"; radius: number; beforeResize: boolean }
  | { kind: "bilateral"; sigmaSpace: number; sigmaColor: number; radius: number; beforeResize: boolean };

export type Settings = Readonly<{
  maxWidth: number;
  maxHeight: number;
  resizeFilter: ResizeFilter;
  filter: FilterSettings;
  quality: number;
  grayscale: boolean;
  progressive: boolean;
  chroma: Chroma;
}>;

export const DEFAULTS: Settings = Object.freeze<Settings>({
  maxWidth: 0,
  maxHeight: 0,
  resizeFilter: "lanczos3",
  filter: { kind: "none" },
  quality: 80,
  grayscale: false,
  progressive: false,
  chroma: "420",
});

const DEFAULT_SIGMA_SPACE = 2;
const DEFAULT_SIGMA_COLOR = 25;
const RESIZE_FILTERS: readonly ResizeFilter[] = ["nearest", "box", "bilinear", "catmull-rom", "lanczos3"];
const INPUT_FORMATS: readonly InputFormat[] = ["gray", "rgb", "rgba", "indexed"];

const option = (ok: boolean, message: string) => {
  if (!ok) throw new ImageError("invalid-option", message);
};
const isUint = (n: unknown): n is number => Number.isInteger(n) && (n as number) >= 0;
const isPositive = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n) && n > 0;

const set = (s: Settings, patch: Partial<Settings>): Settings => Object.freeze({ ...s, ...patch });

export const withFit = (
  s: Settings,
  maxWidth: number,
  maxHeight = 0,
  resizeFilter = s.resizeFilter,
): Settings => {
  option(isUint(maxWidth), `maxWidth must be an integer >= 0, got ${maxWidth}`);
  option(isUint(maxHeight), `maxHeight must be an integer >= 0, got ${maxHeight}`);
  option(RESIZE_FILTERS.includes(resizeFilter), `unknown resize filter ${resizeFilter}`);
  return set(s, { maxWidth, maxHeight, resizeFilter });
};

export const withMedian = (s: Settings, radius = 1, { beforeResize = false } = {}): Settings => {
  option(isUint(radius) && radius >= 1, `median radius must be an integer >= 1, got ${radius}`);
  return set(s, { filter: { kind: "median", radius, beforeResize } });
};

export const withBilateral = (
  s: Settings,
  { sigmaSpace = DEFAULT_SIGMA_SPACE, sigmaColor = DEFAULT_SIGMA_COLOR, radius = 0, beforeResize = false } =
    {},
): Settings => {
  option(isPositive(sigmaSpace), `sigmaSpace must be > 0, got ${sigmaSpace}`);
  option(isPositive(sigmaColor), `sigmaColor must be > 0, got ${sigmaColor}`);
  option(isUint(radius), `bilateral radius must be an integer >= 0 (0 = from sigmaSpace), got ${radius}`);
  return set(s, { filter: { kind: "bilateral", sigmaSpace, sigmaColor, radius, beforeResize } });
};

export const withQuality = (s: Settings, quality: number): Settings => {
  option(
    Number.isInteger(quality) && quality >= 1 && quality <= 100,
    `quality must be 1-100, got ${quality}`,
  );
  return set(s, { quality });
};

export const withGrayscale = (s: Settings): Settings => set(s, { grayscale: true });
export const withProgressive = (s: Settings): Settings => set(s, { progressive: true });

export const withChroma = (s: Settings, chroma: Chroma): Settings => {
  option(chroma === "420" || chroma === "444", `chroma must be "420" or "444", got ${chroma}`);
  return set(s, { chroma });
};

/** Private ABI: order and codes must match `unpack_options` in crate/src/lib.rs. */
export const packOptions = (s: Settings): Float64Array => {
  const f = s.filter;
  return new Float64Array([
    s.maxWidth,
    s.maxHeight,
    RESIZE_FILTERS.indexOf(s.resizeFilter),
    f.kind === "none" ? 0 : f.kind === "median" ? 1 : 2,
    f.kind === "none" ? 0 : f.radius,
    f.kind === "bilateral" ? f.sigmaSpace : DEFAULT_SIGMA_SPACE,
    f.kind === "bilateral" ? f.sigmaColor : DEFAULT_SIGMA_COLOR,
    f.kind !== "none" && f.beforeResize ? 1 : 0,
    s.quality,
    s.grayscale ? 1 : 0,
    s.progressive ? 1 : 0,
    s.chroma === "420" ? 1 : 0,
  ]);
};
export type RawCall = {
  kind: "raw";
  pixels: Uint8Array;
  width: number;
  height: number;
  format: number;
  bits: number;
  palette: Uint8Array | undefined;
};
export type EncodedCall = { kind: "encoded"; bytes: Uint8Array };

const isJpeg = (b: Uint8Array) => b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff;
const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const isPng = (b: Uint8Array) => b.length >= 8 && PNG_MAGIC.every((v, i) => b[i] === v);

const input = (ok: boolean, message: string) => {
  if (!ok) throw new ImageError("invalid-input", message);
};

/** Validates `run()` input and maps it to a backend call. Throws ImageError. */
export const toCall = (value: Input): RawCall | EncodedCall => {
  if (value instanceof Uint8Array) {
    if (!isJpeg(value) && !isPng(value)) {
      throw new ImageError("unsupported-format", "encoded input must be a JPEG or PNG");
    }
    return { kind: "encoded", bytes: value };
  }
  input(typeof value === "object" && value !== null, "input must be a Uint8Array or a raw input object");
  const { pixels, width, height, format } = value;
  const bits = value.bits ?? 8;
  input(pixels instanceof Uint8Array, "pixels must be a Uint8Array");
  input(isUint(width) && width > 0 && isUint(height) && height > 0, "width and height must be integers > 0");
  input(INPUT_FORMATS.includes(format), `unknown input format ${format}`);
  const packed = format === "gray" || format === "indexed";
  input(
    packed ? [1, 2, 4, 8].includes(bits) : bits === 8,
    `unsupported bits per component ${bits} for ${format} (${packed ? "1, 2, 4 or 8" : "8"})`,
  );
  const samplesPerPixel = format === "rgb" ? 3 : format === "rgba" ? 4 : 1;
  const needed = Math.ceil((width * samplesPerPixel * bits) / 8) * height;
  input(pixels.length >= needed, `pixel buffer too small: got ${pixels.length} bytes, need ${needed}`);
  const palette = value.format === "indexed" ? value.palette : undefined;
  if (format === "indexed") {
    input(
      palette instanceof Uint8Array && palette.length >= 3 && palette.length % 3 === 0,
      "indexed input requires a palette of RGB triplets",
    );
  }
  return { kind: "raw", pixels, width, height, format: INPUT_FORMATS.indexOf(format), bits, palette };
};

/** Backend output: width u32 LE, height u32 LE, channels u8, then JPEG bytes (see `with_header` in lib.rs). */
export const parseResult = (out: Uint8Array): JpegResult => {
  const view = new DataView(out.buffer, out.byteOffset, out.byteLength);
  return {
    width: view.getUint32(0, true),
    height: view.getUint32(4, true),
    channels: out[8] === 1 ? 1 : 3,
    bytes: out.slice(9),
  };
};

/** Maps a backend failure (message prefixed by stage in Rust) to an ImageError. */
export const fromBackendError = (e: unknown): ImageError => {
  if (e instanceof ImageError) return e;
  const message = e instanceof Error ? e.message : String(e);
  const [, prefix, rest] = /^(input|decode): (.*)$/s.exec(message) ?? [];
  const code = prefix === "input" ? "invalid-input" : prefix === "decode" ? "unsupported-format" : "internal";
  return new ImageError(code, rest ?? message, { cause: e });
};
