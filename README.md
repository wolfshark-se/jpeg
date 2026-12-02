# @wolfshark/jpeg

Rust image pipeline compiled to wasm. Takes decoded samples (e.g. from PDF image XObjects) or JPEG/PNG,
resizes, denoises (median/bilateral) and encodes JPEG.

- `crate/` - Rust: `fast_image_resize`, own filters, unit tests; JPEG encoding via jpegli (C++,
  `crate/src/jpegli_shim.cc`, built by `crate/build.rs`)
- `third_party/jpegli` - git submodule (BSD-3-Clause)
- `src/` - TypeScript public API. `core.ts` is pure logic (settings, validation, input checks, ABI mapping)
  with unit tests; `backend.ts` is the only module that touches the wasm build; `index.ts` is the entry
- `dist/` - gitignored build output: Emscripten (`wasm32-unknown-emscripten` + wasm-bindgen)
  `image_ops.js`/`image_ops.wasm`, plus `tsc` output of `src/` (`index.js`, `index.d.ts`, ...)
- `package.json` `exports`: `.` -> `dist/index.js` for every runtime; `./wasm` -> the binary

The wasm-bindgen exports are private: only `dist/index.js` is public, so the backend can be replaced without
breaking consumers.

Releases are tagged commits (`vX.Y.Z`) that contain only `dist/`, `package.json`, `LICENSE`, `README.md` and
`THIRD_PARTY_NOTICES.txt`, parented on the source commit they were built from; see
`.github/workflows/release.yml`. `main` never contains `dist/`.

## Build and test

Requires `deno`, `cmake`, `ninja`, a host C++ compiler, `rustup target add wasm32-unknown-emscripten`,
Emscripten >= 6.0.10 with `emcc` on `PATH` (emsdk: `source emsdk_env.sh`), and
`cargo install wasm-bindgen-cli --version <wasm-bindgen version in Cargo.lock>` (emcc runs it at link time).
Fetch jpegli and the nested submodules its build needs (not its test data):

```
git submodule update --init third_party/jpegli && git -C third_party/jpegli submodule update --init --depth 1 third_party/highway third_party/libjpeg-turbo third_party/lcms
```

Node consumers need Node >= 22 (wasm exceptions + `WebAssembly.JSTag`).

```
deno task build              # cargo (emscripten target) -> dist/, then tsc src/ -> dist/
deno task test               # TS unit tests (src/*.test.ts)
deno task test:integration   # Deno integration test through dist/index.js
cd crate && cargo test       # host build, jpegli compiled natively
```

## Install

```
npm i github:wolfshark-se/jpeg#v0.2.0
```

## Usage

```ts
import { configure, ImageError, jpeg } from "@wolfshark/jpeg";
// Deno, direct URL to a tagged commit:
// import { jpeg } from "https://raw.githubusercontent.com/wolfshark-se/jpeg/v0.2.0/dist/index.js";

const preset = jpeg().fit(1200).bilateral().quality(80).grayscale();

// encoded JPEG or PNG (detected from the bytes)
const out = await preset.run(bytes);
// raw samples, rows padded to a byte boundary
const out2 = await preset.run({ pixels, width, height, format: "indexed", bits: 1, palette });
// -> { bytes: Uint8Array, width, height, channels: 1 | 3 }
```

Presets are immutable: every method returns a new preset, so a base can be shared and derived
(`const thumb = preset.fit(200)`). The backend loads lazily on the first `run()`.

| method                                                            | meaning                                                                                                                                   | default                 |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| `fit(maxWidth, maxHeight?, resizeFilter?)`                        | fit-within box, keeps aspect, never upscales, 0 = unconstrained; filter `"nearest" \| "box" \| "bilinear" \| "catmull-rom" \| "lanczos3"` | no resize, `"lanczos3"` |
| `median(radius?, { beforeResize? })`                              | median denoise, radius >= 1                                                                                                               | off; radius 1           |
| `bilateral({ sigmaSpace?, sigmaColor?, radius?, beforeResize? })` | bilateral denoise; sigmaSpace px, sigmaColor 0-255, radius 0 = from sigmaSpace                                                            | off; 2, 25, 0           |
| `quality(n)`                                                      | 1-100                                                                                                                                     | 80                      |
| `grayscale()`                                                     | 1-channel output                                                                                                                          | off                     |
| `progressive()`                                                   | progressive JPEG                                                                                                                          | off                     |
| `chroma("420" \| "444")`                                          | chroma subsampling, ignored for gray output                                                                                               | `"420"`                 |

`beforeResize` applies the filter at source resolution instead of after resizing.

Raw input: `format` `"gray"` and `"indexed"` accept `bits` 1/2/4/8, `"rgb"`/`"rgba"` 8 only (default 8).
`palette` (RGB triplets) is required for `"indexed"`; out-of-range indices clamp to the last entry. RGBA is
composited onto white. `channels` in the result is the actual output: gray input stays 1 channel without
`grayscale()`.

Errors are `ImageError` with a `code`: `"invalid-option"` (thrown by preset methods), `"invalid-input"`,
`"unsupported-format"`, `"internal"` (rejected by `run()`). The original message is in `cause`.

### Vite / browser

`configure({ wasmUrl })` must be called before the first `run()`. The default (wasm next to `dist/index.js`,
via `import.meta.url`) works in Node, Deno and `vite build`, but not in the Vite dev server, because
dependency pre-bundling rewrites the wasm URL to a path Vite does not serve. Either pass the `?url` import:

```js
import { configure } from "@wolfshark/jpeg";
import wasmUrl from "@wolfshark/jpeg/wasm?url";
configure({ wasmUrl });
```

or add `optimizeDeps: { exclude: ["@wolfshark/jpeg"] }` to `vite.config.js`.

## Notes

- JPEG encoder is jpegli. It does not build for wasm32-unknown-unknown, hence the Emscripten target;
  background in `docs/mozjpeg-wasm-research.md`.
- The wasm ABI is private: two flat functions (`process_raw`, `process_encoded`) take a packed `Float64Array`
  of option codes (order shared by `packOptions` in `src/core.ts` and `unpack_options` in `crate/src/lib.rs`)
  and return a 9-byte header (width, height, channels) followed by the JPEG. Rust errors are prefixed `input:`
  / `decode:` for mapping to `ImageError` codes. `process` is avoided as a name: a top-level `process` in
  Emscripten's glue would shadow Node's global.
- Built with `+simd128`, 1 MB stack (`crate/.cargo/config.toml`).

## License

MIT, see `LICENSE`. The wasm build bundles third-party code (jpegli, Highway, libjpeg-turbo headers, Rust
crates, Emscripten runtime) under MIT, BSD-3-Clause and IJG terms; notices are in `THIRD_PARTY_NOTICES.txt`,
which ships in the npm package. This software is based in part on the work of the Independent JPEG Group.
