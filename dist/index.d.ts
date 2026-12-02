import { type Chroma, type Input, type JpegResult, type ResizeFilter } from "./core.js";
export { ImageError } from "./core.js";
export type { Chroma, ImageErrorCode, Input, InputFormat, JpegResult, RawInput, ResizeFilter, } from "./core.js";
/** Immutable JPEG preset. Every method returns a new preset; invalid values throw `ImageError("invalid-option")`. */
export interface JpegPreset {
    /** Fit within maxWidth x maxHeight (0 = unconstrained), keeping aspect ratio. Never upscales. */
    fit(maxWidth: number, maxHeight?: number, resizeFilter?: ResizeFilter): JpegPreset;
    /** Median denoise, window radius >= 1. */
    median(radius?: number, options?: {
        beforeResize?: boolean;
    }): JpegPreset;
    /** Bilateral denoise. sigmaSpace in px, sigmaColor in 0-255 units, radius 0 = derived from sigmaSpace. */
    bilateral(options?: {
        sigmaSpace?: number;
        sigmaColor?: number;
        radius?: number;
        beforeResize?: boolean;
    }): JpegPreset;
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
/** A JPEG preset with defaults: no resize, no filter, quality 80, 4:2:0. */
export declare const jpeg: () => JpegPreset;
/**
 * Optional, before the first `run()`. `wasmUrl` overrides where the backend binary is loaded from,
 * e.g. `import wasmUrl from "@wolfshark/jpeg/wasm?url"` for the Vite dev server.
 */
export declare const configure: (options: {
    wasmUrl?: string | URL;
}) => void;
