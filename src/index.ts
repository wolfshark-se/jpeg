// @ts-self-types="./index.d.ts"
import { execute, setWasmUrl } from "./backend.ts";
import {
  type Chroma,
  DEFAULTS,
  fromBackendError,
  type Input,
  type JpegResult,
  packOptions,
  parseResult,
  type ResizeFilter,
  type Settings,
  toCall,
  withBilateral,
  withChroma,
  withFit,
  withGrayscale,
  withMedian,
  withProgressive,
  withQuality,
} from "./core.ts";

export { ImageError } from "./core.ts";
export type {
  Chroma,
  ImageErrorCode,
  Input,
  InputFormat,
  JpegResult,
  RawInput,
  ResizeFilter,
} from "./core.ts";

/** Immutable JPEG preset. Every method returns a new preset; invalid values throw `ImageError("invalid-option")`. */
export interface JpegPreset {
  /** Fit within maxWidth x maxHeight (0 = unconstrained), keeping aspect ratio. Never upscales. */
  fit(maxWidth: number, maxHeight?: number, resizeFilter?: ResizeFilter): JpegPreset;
  /** Median denoise, window radius >= 1. */
  median(radius?: number, options?: { beforeResize?: boolean }): JpegPreset;
  /** Bilateral denoise. sigmaSpace in px, sigmaColor in 0-255 units, radius 0 = derived from sigmaSpace. */
  bilateral(
    options?: { sigmaSpace?: number; sigmaColor?: number; radius?: number; beforeResize?: boolean },
  ): JpegPreset;
  /** JPEG quality 1-100. Default 80. */
  quality(quality: number): JpegPreset;
  /** 1-channel output. */
  grayscale(): JpegPreset;
  progressive(): JpegPreset;
  /** Chroma subsampling, ignored for gray output. Default "420". */
  chroma(chroma: Chroma): JpegPreset;
  /** Encodes a JPEG or PNG (format detected) or raw samples. Rejects with `ImageError`. */
  run(input: Input): Promise<JpegResult>;
}

const run = async (s: Settings, input: Input): Promise<JpegResult> => {
  try {
    return parseResult(await execute(toCall(input), packOptions(s)));
  } catch (e) {
    throw fromBackendError(e);
  }
};

const preset = (s: Settings): JpegPreset =>
  Object.freeze<JpegPreset>({
    fit: (w, h, f) => preset(withFit(s, w, h, f)),
    median: (r, o) => preset(withMedian(s, r, o)),
    bilateral: (o) => preset(withBilateral(s, o)),
    quality: (q) => preset(withQuality(s, q)),
    grayscale: () => preset(withGrayscale(s)),
    progressive: () => preset(withProgressive(s)),
    chroma: (c) => preset(withChroma(s, c)),
    run: (input) => run(s, input),
  });

/** A JPEG preset with defaults: no resize, no filter, quality 80, 4:2:0. */
export const jpeg = (): JpegPreset => preset(DEFAULTS);

/**
 * Optional, before the first `run()`. `wasmUrl` overrides where the backend binary is loaded from,
 * e.g. `import wasmUrl from "@wolfshark/jpeg/wasm?url"` for the Vite dev server.
 */
export const configure = (options: { wasmUrl?: string | URL }): void => setWasmUrl(options.wasmUrl);
