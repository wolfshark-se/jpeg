import { type EncodedCall, type RawCall } from "./core.js";
export declare const setWasmUrl: (url: string | URL | undefined) => void;
/** Returns the backend's raw output (header + JPEG); see `parseResult`. */
export declare const execute: (call: RawCall | EncodedCall, options: Float64Array) => Promise<Uint8Array>;
