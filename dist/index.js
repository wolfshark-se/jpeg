// @ts-self-types="./index.d.ts"
import { execute, setWasmUrl } from "./backend.js";
import { DEFAULTS, fromBackendError, packOptions, parseResult, toCall, withBilateral, withChroma, withFit, withGrayscale, withMedian, withProgressive, withQuality, } from "./core.js";
export { ImageError } from "./core.js";
const run = async (s, input) => {
    try {
        return parseResult(await execute(toCall(input), packOptions(s)));
    }
    catch (e) {
        throw fromBackendError(e);
    }
};
const preset = (s) => Object.freeze({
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
export const jpeg = () => preset(DEFAULTS);
/**
 * Optional, before the first `run()`. `wasmUrl` overrides where the backend binary is loaded from,
 * e.g. `import wasmUrl from "@wolfshark/jpeg/wasm?url"` for the Vite dev server.
 */
export const configure = (options) => setWasmUrl(options.wasmUrl);
