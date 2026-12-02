export type ResizeFilter = "nearest" | "box" | "bilinear" | "catmull-rom" | "lanczos3";
export type Chroma = "420" | "444";
export type InputFormat = "gray" | "rgb" | "rgba" | "indexed";
/** Raw decoded samples (e.g. a PDF image XObject). Rows are padded to a byte boundary. */
export type RawInput = {
    pixels: Uint8Array;
    width: number;
    height: number;
} & ({
    format: "gray";
    bits?: 1 | 2 | 4 | 8;
} | {
    format: "rgb" | "rgba";
    bits?: 8;
}
/** `palette`: RGB triplets. Out-of-range indices clamp to the last entry. */
 | {
    format: "indexed";
    bits?: 1 | 2 | 4 | 8;
    palette: Uint8Array;
});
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
export declare class ImageError extends Error {
    readonly code: ImageErrorCode;
    name: string;
    constructor(code: ImageErrorCode, message: string, options?: {
        cause?: unknown;
    });
}
export type FilterSettings = {
    kind: "none";
} | {
    kind: "median";
    radius: number;
    beforeResize: boolean;
} | {
    kind: "bilateral";
    sigmaSpace: number;
    sigmaColor: number;
    radius: number;
    beforeResize: boolean;
};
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
export declare const DEFAULTS: Settings;
export declare const withFit: (s: Settings, maxWidth: number, maxHeight?: number, resizeFilter?: ResizeFilter) => Settings;
export declare const withMedian: (s: Settings, radius?: number, { beforeResize }?: {
    beforeResize?: boolean | undefined;
}) => Settings;
export declare const withBilateral: (s: Settings, { sigmaSpace, sigmaColor, radius, beforeResize }?: {
    sigmaSpace?: number | undefined;
    sigmaColor?: number | undefined;
    radius?: number | undefined;
    beforeResize?: boolean | undefined;
}) => Settings;
export declare const withQuality: (s: Settings, quality: number) => Settings;
export declare const withGrayscale: (s: Settings) => Settings;
export declare const withProgressive: (s: Settings) => Settings;
export declare const withChroma: (s: Settings, chroma: Chroma) => Settings;
/** Private ABI: order and codes must match `unpack_options` in crate/src/lib.rs. */
export declare const packOptions: (s: Settings) => Float64Array;
export type RawCall = {
    kind: "raw";
    pixels: Uint8Array;
    width: number;
    height: number;
    format: number;
    bits: number;
    palette: Uint8Array | undefined;
};
export type EncodedCall = {
    kind: "encoded";
    bytes: Uint8Array;
};
/** Validates `run()` input and maps it to a backend call. Throws ImageError. */
export declare const toCall: (value: Input) => RawCall | EncodedCall;
/** Backend output: width u32 LE, height u32 LE, channels u8, then JPEG bytes (see `with_header` in lib.rs). */
export declare const parseResult: (out: Uint8Array) => JpegResult;
/** Maps a backend failure (message prefixed by stage in Rust) to an ImageError. */
export declare const fromBackendError: (e: unknown) => ImageError;
