# mozjpeg on wasm32-unknown-unknown (wasm-pack --target web): research

Date: 2026-11-12. Toolchain on this machine: rustc 1.98.0, cargo 1.98.0, wasm-pack 0.15.1, wasm-bindgen CLI
0.2.130 (wasm-pack cache), clang 23.1.4 (/usr/bin/clang), wasm-ld present, nasm absent, emcc absent, wasi-sdk
absent (downloaded wasi-sdk-34 into the scratchpad for tests only). Pacman:
`extra/wasi-libc 1:0+659+2e6fb9d8-2`, `extra/wasi-compiler-rt 23.1.4-1`, `extra/wasi-libc++`,
`extra/wasi-libc++abi`, `cachyos/wasi-sdk-git`, `extra/emscripten 7.0.0-1` exist in repos; none installed.

Throwaway crates and all build outputs live under
`/home/mikael/tmp/claude-1000/-home-mikael-projects-image/cb836731-bee1-467f-a5c8-5b90bbb5a4e4/scratchpad/try/`.
Resolved versions: `mozjpeg 0.10.13`, `mozjpeg-sys 2.2.3`, `cc 1.11.1`, `libc 0.2.191`, `nasm-rs 0.3.2`. Note:
`rustup target add wasm32-wasip1` was run on this machine for route 3.

## TL;DR (ranked)

1. `mozjpeg-rs` 0.9.2 (imazen, BSD-3-Clause, pure Rust, `forbid(unsafe_code)`): byte-identical to C mozjpeg
   for baseline/progressive without trellis, trellis implemented. Builds unchanged for wasm32-unknown-unknown
   with `+simd128` (verified). ~185 KB wasm before wasm-opt (-O3: 158 KB) vs ~94 KB (79 KB) for `jpeg-encoder`
   in an equivalent minimal cdylib. No toolchain or CI changes.
2. Keep `jpeg-encoder` 0.7.1 (progressive, optimized Huffman, custom quant tables, subsampling; no trellis, no
   deringing, no scan optimization) if the size delta matters more than compression.
3. `@jsquash/jpeg` 1.6.0 (Emscripten build of mozjpeg 3.3.1, Apache-2.0 wrapper + IJG/BSD/zlib codec) loaded
   from JS next to the Rust module: full mozjpeg option surface, +252 KB wasm +38 KB JS, second wasm module,
   Deno/Node need manual wasm init. Reasonable if exact C mozjpeg behaviour is required.
4. `mozjpeg-sys` raw FFI + wasi-sdk sysroot on wasm32-unknown-unknown: works (verified end to end under Deno)
   but requires compiling the C with `--target=wasm32-wasip1`, linking wasi `libc.a`, a hand-written
   `wasi_snapshot_preview1` shim, an import map / bundler alias for the generated glue, wasi-sdk in CI, unsafe
   FFI, and errors surface as `proc_exit` -> JS exception. The safe `mozjpeg` crate does not compile for this
   target at all (`libc::free`/`libc::fdopen` missing).
5. wasm32-wasip1 + wasm-bindgen: wasm-bindgen 0.2.123+ deliberately compiles `#[wasm_bindgen]` items as
   panicking stubs on `target_os = "wasi"`; verified: the exported function vanishes from the output. Dead end
   with wasm-bindgen; only viable without it (manual C ABI exports + browser WASI shim).
6. wasm32-unknown-emscripten: supported by wasm-bindgen since 0.2.115 (guide page exists), but needs
   Emscripten >= 6.0.10, a bin crate (not cdylib), emcc runs the wasm-bindgen CLI at link time, and wasm-pack
   support is still an open PR (#1583). Largest change to the build; not recommended.
7. zenjpeg 0.8.4 / jpegli-rs 0.12.0 (imazen): pure Rust, build for wasm, more compression features (jpegli
   AQ + trellis hybrid) but AGPL-3.0-only OR commercial, and ~511 KB wasm. License is the blocker.

## 1. mozjpeg / mozjpeg-sys on wasm

Facts from the crate sources (`mozjpeg-sys 2.2.3`, `mozjpeg 0.10.13`, cargo registry copies):

- `mozjpeg-sys/src/build.rs` has no wasm support beyond a warning. Lines 34-38:
  ```rust
  // cc crate needs emscripten target to use correct `ar`
  if env::var("TARGET").map_or(false, |t| t == "wasm32-unknown-unknown") {
      println!("cargo:warning=If the build fails, try using wasm32-unknown-emscripten target instead");
  ```
  and line 200-202:
  `let with_simd = cfg!(feature = "with_simd") && target_arch != "wasm32" // no WASM-SIMD support here`. So
  SIMD/nasm is skipped on wasm32 (plain C build, `jsimd_none.c`). It never emits `rustc-link-lib`, never
  handles `target_os = "wasi"`/`"emscripten"`, and never sets a sysroot. Sources:
  https://github.com/kornelski/mozjpeg-sys/blob/main/src/build.rs
- `unwinding` feature (default, and forced on by the `mozjpeg` crate) adds `-fexceptions` to the C build and
  prints `libjpeg will not be able to gracefully handle errors when used with panic=abort` (build.rs lines
  19-21, 40-42). Cargo.toml features: `default = ["parallel", "unwinding", "nasm_simd"]`, `with_simd`,
  `nasm_simd` (= `with_simd` + nasm-rs), `arith_enc`, `arith_dec`, `icc_io`, `jpegtran`, `turbojpeg_api`,
  `jpeg70_abi`, `jpeg80_abi`. For wasm only `unwinding` and `parallel` have any effect; the SIMD ones are
  no-ops because of the `target_arch != "wasm32"` guard. Source:
  https://github.com/kornelski/mozjpeg-sys/blob/main/Cargo.toml
- Error handling in the Rust wrapper: no setjmp. `mozjpeg/src/errormgr.rs` installs an
  `extern "C-unwind" fn unwind_error_exit` that calls `std::panic::resume_unwind(Box::new(msg))`; README:
  "It's necessary to wrap all uses of this library in `catch_unwind`" and "In crates compiled with
  `panic=abort`, any JPEG error aborts the process". The vendored C only mentions setjmp in comments
  (`jerror.c`) and in the CLI tools (`cjpeg.c`, `turbojpeg.c`), which are not compiled. Sources:
  https://github.com/ImageOptim/mozjpeg-rust/blob/main/src/errormgr.rs ,
  https://github.com/ImageOptim/mozjpeg-rust/blob/main/README.md
- rustc: `wasm32-unknown-unknown` is `-Cpanic=abort` by default; `-Cpanic=unwind` needs nightly,
  `-Zbuild-std`, and currently legacy EH instructions unless `-Cllvm-args=-wasm-use-legacy-eh=false`. So with
  this project's `panic = "abort"` any libjpeg error through the `mozjpeg` crate is a trap. Source:
  https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-unknown-unknown.html
- The `mozjpeg` crate itself does not compile for wasm32-unknown-unknown regardless of the C build: `libc`
  0.2.191 has no module for `target_os = "unknown"` (falls into `// non-supported targets: empty...`,
  src/lib.rs line 359), so:
  ```
  error[E0432]: unresolved import `libc::free`   --> mozjpeg-0.10.13/src/lib.rs:27:5
  error[E0432]: unresolved import `libc::fdopen` --> mozjpeg-0.10.13/src/decompress.rs:16:5
  ```
  Source: https://github.com/rust-lang/libc/blob/main/src/lib.rs (cfg_if chain; wasi branch only).
- Maintainer position: ImageOptim/mozjpeg-rust#11 ("wasm-pack build error", 2020, closed): kornelski: "Your C
  compiler is picking up headers for the native architecture, which can't possibly work", "Have you tried
  `wasm32-unknown-emscripten` target?", "It looks like you need to export `AR=emar`". Source:
  https://github.com/ImageOptim/mozjpeg-rust/issues/11
- Actual error with default toolchain (`cargo build --target wasm32-unknown-unknown`, throwaway crate):
  ```
  vendor/jinclude.h:37:10: fatal error: 'stdlib.h' file not found
  error occurred in cc-rs: command did not execute successfully (status code exit status: 1):
  "clang" "-O0" ... "--target=wasm32-unknown-unknown" "-I" ".../out/include" "-I" ".../mozjpeg-sys-2.2.3/vendor"
  "-w" "-fexceptions" "-o" ".../jsimd_none.o" "-c" "vendor/jsimd_none.c"
  --- stderr
  If the build fails, try using wasm32-unknown-emscripten target instead
  ```
  This matches the README statement in this repo: no libc headers for the target.
- Vendored mozjpeg version is not recorded in the vendor dir; build.rs writes `JVERSION` = `CARGO_PKG_VERSION`
  (2.2.3). Unverified which upstream mozjpeg tag it tracks.

## 2. wasi-sdk sysroot with cc-rs on wasm32-unknown-unknown

cc-rs 1.11.1 behaviour (src/lib.rs, local copy):

- Env var forms, most to least specific: `CC_wasm32-unknown-unknown`, `CC_wasm32_unknown_unknown`,
  `TARGET_CC`, `CC`; same for `CFLAGS` (all set forms are concatenated), `AR`. `CRATE_CC_NO_DEFAULTS` drops
  default flags. Source: https://docs.rs/cc/latest/cc/ (Environment variables).
- `WASI_SYSROOT` / `WASI_SDK_PATH` are honoured only when `target.os == "wasi"` (line ~3058:
  `if target.os == "wasi" { ... --sysroot=... }`; C++ link directives only under `target.os == "wasi"` or
  `"linux"` (WALI)). For wasm32-unknown-unknown cc-rs adds `--target=wasm32-unknown-unknown`, skips `-fPIC`
  (`target.arch != "wasm32"`), and adds no sysroot or `-isystem`. The `-fPIC` in the error above comes from
  mozjpeg-sys calling `c.pic(true)`. Source: https://github.com/rust-lang/cc-rs/blob/main/src/lib.rs
- wasi-sdk 34 (2026-08-25, 183 MB tar.gz, x86_64-linux) sysroot layout:
  `include/{wasm32-wasip1,
  wasm32-wasip1-threads,wasm32-wasip2,wasm32-wasip3}`,
  `lib/wasm32-wasip1/{libc.a,libsetjmp.a,...}`. Source: https://github.com/WebAssembly/wasi-sdk/releases (tag
  wasi-sdk-34)
- Arch `wasi-libc` installs to `/usr/share/wasi-sysroot` with `include/` and `lib/` for `wasm32-wasi`,
  `wasm32-wasip1`, `wasm32-wasip1-threads`, `wasm32-wasip2`, including `libsetjmp.a`. Source:
  https://archlinux.org/packages/extra/any/wasi-libc/files/

Tested, attempt 1 (headers via `--sysroot` + `-isystem`, keep `--target=wasm32-unknown-unknown`): fails,
wasi-libc headers refuse non-WASI triples:

```
.../wasi-sysroot/include/wasm32-wasip1/wasi/version.h:5:2: error: <wasi/version.h> is only supported on WASI platforms.
```

Tested, attempt 2 (compile C as wasip1, link wasi libc.a into the unknown-unknown module). Works for
`mozjpeg-sys` with a raw-FFI wrapper (`mozjpeg = ...` fails, see section 1):

```
SDK=/path/to/wasi-sdk-34.0-x86_64-linux
SYS=$SDK/share/wasi-sysroot
CC_wasm32_unknown_unknown=$SDK/bin/clang \
AR_wasm32_unknown_unknown=$SDK/bin/llvm-ar \
CFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1 --sysroot=$SYS" \
RUSTFLAGS="-L $SYS/lib/wasm32-wasip1 -l static=c" \
cargo build --release --target wasm32-unknown-unknown
```

(clang takes the last `--target`; cc-rs appends CFLAGS after its own flags.) Result for a cdylib with one
`#[wasm_bindgen] pub fn encode(...)` calling `jpeg_std_error`/`jpeg_CreateCompress`/`jpeg_mem_dest`/
`jpeg_simple_progression`/...: 409 KB wasm, `wasm-bindgen --target web` succeeds (0.2.130), but the module
imports

```
wasi_snapshot_preview1.clock_time_get, fd_close, fd_seek, fd_write, proc_exit
```

and the generated `mozsys.js` contains `import * as import1 from "wasi_snapshot_preview1"` (bare specifier,
must be resolved by an import map or bundler alias). With a 5-function shim (`fd_write` must fill `nwritten`,
otherwise musl's stdio loops forever) under Deno 2.9.8:

```
ok bytes= 331 SOI= ff d8 EOI= ff d9
[fd_write fd=2] Empty JPEG image (DNL not supported)
h=0 error: Error: proc_exit(1)
after error, instance still usable, bytes= 331
```

Caveats: raw `unsafe` FFI (the safe wrapper is unusable), C `exit()` path leaks the `cinfo` and relies on the
shim throwing, wasi-sdk (183 MB) needed on every dev machine and in GitHub Actions (download + extract step,
or Arch `wasi-libc` + `wasi-compiler-rt` locally; `cc` must still be told `--target=wasm32-wasip1`), C
`-fexceptions` is meaningless with panic=abort, mozjpeg SIMD off. setjmp is not an issue for the Rust wrapper
path (not used), but if any C path used it: wasi-libc only supports setjmp/longjmp through Wasm EH
(`-mllvm -wasm-enable-sjlj`, `-lsetjmp`, optionally `-mllvm -wasm-use-legacy-eh=false`), `setjmp.h` otherwise
`#error`s. Sources: https://github.com/WebAssembly/wasi-sdk/blob/main/SetjmpLongjmp.md ,
https://github.com/WebAssembly/wasi-libc/blob/main/libc-top-half/musl/include/setjmp.h ,
https://github.com/WebAssembly/wasi-libc/pull/467

## 3. wasm32-wasip1 + wasm-bindgen

- rustc: `wasm32-wasip1` is Tier 2, ships a precompiled wasi-libc so pure Rust needs no clang; "If there is
  actual interoperation with C ... use wasi-sdk ... version 34 is the minimum needed"; imports from
  `wasi_snapshot_preview1`; panic=abort by default; renamed from `wasm32-wasi` in March 2024. Source:
  https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-wasip1.html
- wasm-bindgen guide "Supported Rust Targets": designed for wasm32-unknown-unknown, also supports
  wasm32-unknown-emscripten; WASI is not mentioned. Source:
  https://wasm-bindgen.github.io/wasm-bindgen/reference/rust-targets.html
- Tracking issue wasm-bindgen#3421 "WASI support": open, "help wanted", last comment 2025-07-30; the
  maintainer called WASI-in-browser via wasm-bindgen "a mistake that will only lead to confusion"; browser
  shims (`@bjorn3/browser_wasi_shim`, wasmer-js, jco) are the community workaround. Source:
  https://github.com/wasm-bindgen/wasm-bindgen/issues/3421
- ABI: Rust 1.89 made the spec C ABI the default on wasm32-unknown-unknown, closing wasm-bindgen#3454 ("This
  has been addressed by Rust v1.89", 2025-09-17). So the ABI is no longer the blocker. Sources:
  https://github.com/wasm-bindgen/wasm-bindgen/issues/3454 ,
  https://blog.rust-lang.org/2025/04/04/c-abi-changes-for-wasm32-unknown-unknown/
- The actual blocker: wasm-bindgen 0.2.123 (PR #5175, merged 2026-06-03) "Fixed WASI targets
  (`wasm32-wasip1`/`wasm32-wasip2`) emitting unresolved `__wbindgen_placeholder__` imports" by excluding
  `target_os = "wasi"` from the JS codegen gate; on WASI the macros expand to "target-independent fallback
  stubs, which are just Rust functions that panic at runtime if called". Sources:
  https://github.com/wasm-bindgen/wasm-bindgen/pull/5175 ,
  https://github.com/wasm-bindgen/wasm-bindgen/blob/main/CHANGELOG.md
- Verified locally: `mozjpeg 0.10.13` + `wasm-bindgen 0.2.130` cdylib builds for `wasm32-wasip1` with
  `WASI_SDK_PATH`/`WASI_SYSROOT`/`CC_wasm32_wasip1` set (44 KB), `wasm-bindgen --target web` and even
  `CARGO_BUILD_TARGET=wasm32-wasip1 wasm-pack build --target web` complete, but the output has no `encode`
  export or `.d.ts` entry (exports:
  `memory __abort_handler __instance_terminated
  __wbindgen_externrefs __wbindgen_start`) and still imports
  `wasi_snapshot_preview1.{environ_get,
  environ_sizes_get, fd_write, proc_exit}`. wasm-pack passes the
  target through (`--target` after `--`, `CARGO_BUILD_TARGET`, `.cargo/config.toml [build] target`, default
  wasm32-unknown-unknown) but does nothing WASI-specific. Source:
  https://github.com/rustwasm/wasm-pack/blob/master/src/command/build.rs
- Without wasm-bindgen: export plain `extern "C"` functions, instantiate with
  `{"wasi_snapshot_preview1": wasi.wasiImport}` from `@bjorn3/browser_wasi_shim` ("A subset of
  wasi_snapshot_preview1 is implemented"). Means rewriting the JS boundary of this project. Not tested.
  Source: https://github.com/bjorn3/browser_wasi_shim/blob/main/README.md

## 4. Emscripten route

- Squoosh `codecs/mozjpeg/Makefile`: mozjpeg v3.3.1 tarball, autotools
  `./configure --disable-shared
  --without-turbojpeg --without-simd --without-arith-enc --without-arith-dec --with-build-date=squoosh`,
  then `$(CXX) ... --bind -s ENVIRONMENT=worker -s EXPORT_ES6=1`; `cpp.Dockerfile` =
  `emscripten/emsdk:2.0.34`, `CFLAGS=-O3 -flto`, `LDFLAGS` with
  `-s FILESYSTEM=0 -s ALLOW_MEMORY_GROWTH=1
  -s TEXTDECODER=2 ...`. Options applied in `enc/mozjpeg_enc.cpp`:
  `JINT_BASE_QUANT_TBL_IDX`, `optimize_coding`, `arith_code`, `smoothing_factor`,
  `JBOOLEAN_USE_SCANS_IN_TRELLIS`, `JBOOLEAN_TRELLIS_EOB_OPT`, `JBOOLEAN_TRELLIS_Q_OPT`,
  `JINT_TRELLIS_NUM_LOOPS`, `JINT_DC_SCAN_OPT_MODE`, `set_quality_ratings` (separate chroma quality), manual
  `h/v_samp_factor`, `jpeg_simple_progression`. Sources:
  https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/mozjpeg/Makefile ,
  https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/cpp.Dockerfile ,
  https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/mozjpeg/enc/mozjpeg_enc.cpp
- Linking Emscripten-built objects into a wasm32-unknown-unknown Rust cdylib: rustc says the target "currently
  has no equivalent in C/C++. There is no C/C++ toolchain for this target" and points to emscripten or wasip1
  for interop. Emscripten objects expect Emscripten's JS runtime (`env.*` imports, its libc/malloc); not
  tested here, treat as not viable. Historic issue wasm-bindgen#2317 (open). Sources:
  https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-unknown-unknown.html ,
  https://github.com/wasm-bindgen/wasm-bindgen/issues/2317
- `wasm32-unknown-emscripten`: Tier 2, "Emscripten 4.0.0 or newer is required", enables `-fwasm-exceptions`
  (legacy) unless `-Cpanic=abort`. Source:
  https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-unknown-emscripten.html
- wasm-bindgen on emscripten: added in 0.2.115 (PR #4443, merged 2026-03-24), guide page added in 0.2.129 and
  marked experimental. Requirements: Emscripten >= 6.0.10 with `emcc` on PATH, wasm-bindgen CLI on PATH at the
  Cargo.lock version (emcc runs it at link time via `-sWASM_BINDGEN`), a _binary_ crate ("A `cdylib` is linked
  as an Emscripten side module, which is not a usable package"), `.cargo/config.toml` rustflags
  `-Crelocation-model=static -Clink-arg=-sWASM_BINDGEN
  -Clink-arg=-sMODULARIZE -Clink-arg=-sEXPORT_ES6`;
  default panic=unwind, needs Node 22+ or a browser with legacy EH + `WebAssembly.JSTag`. Sources:
  https://wasm-bindgen.github.io/wasm-bindgen/reference/emscripten.html ,
  https://github.com/wasm-bindgen/wasm-bindgen/pull/4443 ,
  https://github.com/wasm-bindgen/wasm-bindgen/issues/5237
- wasm-pack: emscripten support is PR wasm-bindgen/wasm-pack#1583, approved but still open (commits to
  2026-09-09); installed wasm-pack 0.15.1 `build --help` lists only `bundler|nodejs|web|no-modules|deno`.
  Source: https://github.com/wasm-bindgen/wasm-pack/pull/1583
- Arch has `extra/emscripten 7.0.0-1` (>= 6.0.10; compatibility with wasm-bindgen 0.2.130 unverified).
- Precedent: `@neslinesli93/mozjpeg-wasm` builds `mozjpeg-sys` with the emscripten target, not unknown-unknown
  (secondary source: https://packagegalaxy.com/javascript/@neslinesli93/mozjpeg-wasm).

## 5. Alternatives

### jpegli

- Google (2024-04-03): "35% compression ratio improvement at high quality", speed "comparable to ...
  libjpeg-turbo and MozJPEG", "API/ABI compatibility with libjpeg-turbo and MozJPEG". Source:
  https://opensource.googleblog.com/2024/04/introducing-jpegli-new-jpeg-coding-library.html
- Rust FFI: `jpegli` 0.1.0 + `jpegli-sys 0.1.0+0.10.2` (Szpadel, BSD-3-Clause, 2024-04-09, C++ sources
  bundled, mozjpeg-rust API with resume_unwind errors). Same C/C++ toolchain problem as mozjpeg-sys plus
  libc++; stale. Not tested. Source: https://crates.io/crates/jpegli
- Pure Rust: `jpegli-rs` 0.12.0 (2026-01-24, AGPL-3.0-or-later, "being renamed to zenjpeg") and `zenjpeg`
  0.8.4 (2026-06-01, `AGPL-3.0-only OR LicenseRef-Imazen-Commercial`, commercial license required for
  closed-source users over $1M/yr). Features: decoder, `trellis` (mozjpeg/hybrid presets), `parallel`; claims
  "identical" SSIMULACRA2 vs C++ jpegli at Q85, +0.64 zensim vs mozjpeg size-matched. Both built for
  wasm32-unknown-unknown here (zenjpeg minimal cdylib with `trellis`: 511 KB, wasm-opt -O3: 436 KB). Sources:
  https://lib.rs/crates/zenjpeg , https://lib.rs/crates/jpegli-rs , https://crates.io/api/v1/crates/zenjpeg

### jpeg-encoder 0.7.1 (current)

- Features: baseline and progressive, chroma subsampling, optimized Huffman tables, custom quantization
  tables, optional AVX2, no_std+alloc, no unsafe by default; MSRV 1.89; license on crates.io
  `(MIT OR Apache-2.0) AND IJG`; last release 2026-07-27. API: `set_progressive`, `set_progressive_scans`,
  `set_optimized_huffman_tables`, `set_quantization_tables`, `set_sampling_factor`, `set_restart_interval`,
  `add_icc_profile`, `add_exif_metadata`. Lacks vs mozjpeg: trellis quantization, overshoot deringing,
  progressive scan optimization (`optimize_scans`), mozjpeg quant table presets (it does allow custom tables),
  separate chroma quality. Sources: https://github.com/vstroebel/jpeg-encoder/blob/main/README.md ,
  https://docs.rs/jpeg-encoder/latest/jpeg_encoder/struct.Encoder.html ,
  https://crates.io/api/v1/crates/jpeg-encoder

### image crate / zune

- `image::codecs::jpeg::JpegEncoder`: `new`, `new_with_quality(1-100)`, `set_pixel_density`, ICC/EXIF;
  subsampling fixed 4:2:2; no progressive, Huffman optimization or quant table control. Source:
  https://docs.rs/image/latest/image/codecs/jpeg/struct.JpegEncoder.html
- zune-image format table: jpeg decoder `zune-jpeg`, encoder `jpeg-encoder` (zune has no JPEG encoder).
  Source: https://github.com/etemesi254/zune-image/blob/dev/README.md

### mozjpeg-rs 0.9.2 (pure Rust mozjpeg port)

- crates.io: "Pure Rust JPEG encoder based on Mozilla's mozjpeg with trellis quantization", BSD-3-Clause, repo
  https://github.com/imazen/mozjpeg-rs, 0.9.2 released 2026-04-17, 164k downloads; edition 2024, rust-version
  1.89; encoder only. README: "byte-identical output to C mozjpeg in baseline and progressive modes", "Trellis
  modes produce 0.05-0.80% smaller files than C mozjpeg", trellis "6% faster than C", baseline huffman-opt
  "4.6x slower" than C (x86 AVX2 numbers).
- DIVERGENCES.md: byte-identical for baseline/progressive without trellis and for `TrellisMode::MozjpegExact`;
  `Optimized` trellis differs intentionally; not implemented: arithmetic coding, multipass trellis
  (`use_scans_in_trellis`), `trellis_q_opt`.
- API: `Encoder::new(Preset)` / `max_compression()` / `progressive_balanced()` / `baseline_optimized()` /
  `fastest()`, `.quality(u8)`, `.progressive(bool)`, `.subsampling(..)`, `.quant_tables(QuantTableIdx)`,
  `.custom_luma_qtable`, `.trellis(TrellisConfig)`, `.optimize_huffman(bool)`, `.optimize_scans(bool)`,
  `.overshoot_deringing(bool)`, `.smoothing(u8)`, `.icc_profile`, `.exif_data`,
  `.encode_rgb/encode_rgba/
  encode_gray[_strided|_to_writer|_with_stop]`, `estimate_resources`.
- Dependencies are pure Rust (`archmage`, `wide`, `zenyuv` "AVX2/NEON/WASM SIMD128", `bytemuck`, `imgref`,
  `rgb`); `mozjpeg-sys` only behind the optional `mozjpeg-sys-config` feature; the C `mozjpeg` crate is a
  dev-dependency only. No wasm-specific cfg. Whether the DCT paths use simd128 (vs scalar autovectorization)
  is unverified; only the color conversion explicitly claims SIMD128.
- Verified: `cargo build --release --target wasm32-unknown-unknown` with `-C target-feature=+simd128`, lto,
  panic=abort: 185,040 B cdylib (wasm-opt -O3: 158,500 B) for a progressive + trellis + optimized Huffman
  encode; `jpeg-encoder` equivalent 94,334 B (78,955 B). Sources: https://crates.io/api/v1/crates/mozjpeg-rs ,
  https://github.com/imazen/mozjpeg-rs/blob/main/README.md ,
  https://github.com/imazen/mozjpeg-rs/blob/main/DIVERGENCES.md ,
  https://github.com/imazen/mozjpeg-rs/blob/main/Cargo.toml ,
  https://docs.rs/mozjpeg-rs/latest/mozjpeg_rs/struct.Encoder.html

### libjpeg-turbo

- libjpeg-turbo.org "What About mozjpeg?": "Progressive JPEG is supported in libjpeg-turbo, but jpgcrush and
  trellis quantization are not"; trellis on optimized baseline "improved the compression ratio by 10-18%
  (average 13%) ... but increased encoding time by approximately 17-40x"; "non-starter for merger with
  libjpeg-turbo". ChangeLog.md (latest 3.2.2) has no trellis/mozjpeg entry. Sources:
  https://libjpeg-turbo.org/About/Mozjpeg ,
  https://github.com/libjpeg-turbo/libjpeg-turbo/blob/main/ChangeLog.md

### @jsquash/jpeg (Emscripten mozjpeg from JS)

- 1.6.0, Apache-2.0, ESM (`"type": "module"`), codec built from Squoosh with `EMSDK_VERSION=3.1.57`,
  `DEFAULT_CFLAGS="-O3 -flto"`, mozjpeg v3.3.1,
  `--host=wasm32 --disable-shared --without-turbojpeg
  --without-simd --without-arith-enc --without-arith-dec`,
  `-s ENVIRONMENT=web,worker -s EXPORT_ES6=1
  -s DYNAMIC_EXECUTION=0 -s MODULARIZE=1`. Codec license: IJG +
  BSD-3-Clause + zlib (LICENSE.codec.md).
- Measured from unpkg: `codec/enc/mozjpeg_enc.wasm` 251,524 B, `mozjpeg_enc.js` 38,422 B,
  `codec/dec/mozjpeg_dec.wasm` 166,470 B (decoder optional, separate entry).
- `encode(data: ImageData, options?: Partial<EncodeOptions>): Promise<ArrayBuffer>`; defaults (`meta.ts`):
  quality 75, baseline false, arithmetic false, progressive true, optimize_coding true, smoothing 0,
  color_space YCbCr, quant_table 3, trellis_multipass false, trellis_opt_zero false, trellis_opt_table false,
  trellis_loops 1, auto_subsample true, chroma_subsample 2, separate_chroma_quality false, chroma_quality 75.
  `init(wasmModule?: WebAssembly.Module,
  moduleOptionOverrides?)` for manual loading. Note: the input is
  `ImageData` (RGBA), so an RGB buffer from the Rust side must be expanded to RGBA.
- Loader: `mozjpeg_enc.js` resolves `new URL("mozjpeg_enc.wasm", import.meta.url)` and uses
  `fetch`/`WebAssembly.instantiateStreaming`, with Node/CloudFlare detection; the Node example instead does
  `fs.readFileSync(... .wasm)` + `WebAssembly.compile` + `init(module)`; the Deno example imports from
  `https://unpkg.com/@jsquash/jpeg@latest?module` and notes "Requires Deno versions greater than v1.39.0"
  (ImageData API). Node version not stated upstream (unverified; Node 22 expected to work via the manual init
  path). README: Node "support is limited and the WASM modules are not optimized for speed with Node.js".
  Sources: https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/README.md ,
  https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/meta.ts ,
  https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/encode.ts ,
  https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/codec/Makefile ,
  https://github.com/jamsinclair/jSquash/blob/main/tools/build-cpp.sh ,
  https://github.com/jamsinclair/jSquash/blob/main/examples/with-node/index.js ,
  https://github.com/jamsinclair/jSquash/blob/main/examples/with-deno/index.js ,
  https://unpkg.com/@jsquash/jpeg@1.6.0/package.json

## 6. Recommendation matrix

| Route                                  | wasm32-unknown-unknown + wasm-bindgen | Dev/CI deps                                                                                                                               | Size (minimal cdylib, pre/post wasm-opt -O3) | Risk                                                                                                                                    |
| -------------------------------------- | ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| mozjpeg-rs 0.9.2                       | yes (verified)                        | none new                                                                                                                                  | 185 KB / 158 KB                              | young crate (0.9, Apr 2026), trellis output not byte-identical unless `MozjpegExact`; no multipass trellis; simd128 coverage unverified |
| jpeg-encoder 0.7.1 (status quo)        | yes                                   | none                                                                                                                                      | 94 KB / 79 KB                                | no trellis/deringing/scan opt; ~8-13% larger files per libjpeg-turbo's numbers for trellis                                              |
| @jsquash/jpeg 1.6.0 from JS            | n/a (separate Emscripten module)      | npm dep; wasm asset copying; Deno/Node manual `init`                                                                                      | +252 KB wasm +38 KB JS (+166 KB if decoder)  | mozjpeg 3.3.1 (old), RGBA `ImageData` input, two wasm modules, Emscripten runtime quirks                                                |
| mozjpeg-sys raw FFI + wasi-sdk sysroot | with caveats (verified in Deno)       | wasi-sdk 34 (183 MB) or Arch `wasi-libc`+`wasi-compiler-rt`; 5 env vars; import map/alias for `wasi_snapshot_preview1`; hand-written shim | 409 KB / not measured                        | unsafe FFI, `mozjpeg` safe crate unusable, C `exit()` on error, memory leak on error, no SIMD, unsupported by both maintainers          |
| wasm32-wasip1 + wasm-bindgen           | no (exports become stubs, verified)   | wasi-sdk for the C                                                                                                                        | 44 KB (no exports)                           | dead end                                                                                                                                |
| wasm32-wasip1 without wasm-bindgen     | n/a                                   | wasi-sdk + browser WASI shim + manual C ABI                                                                                               | not tested                                   | rewrite of JS boundary; `mozjpeg` crate errors abort                                                                                    |
| wasm32-unknown-emscripten              | yes, experimental (0.2.115+)          | emsdk >= 6.0.10 (Arch 7.0.0), bin crate, wasm-bindgen CLI on PATH; wasm-pack PR #1583 unmerged                                            | not tested                                   | build pipeline rewrite, experimental                                                                                                    |
| zenjpeg 0.8.4                          | yes (verified)                        | none                                                                                                                                      | 511 KB / 436 KB                              | AGPL-3.0-only or commercial license                                                                                                     |

Ranked recommendation:

1. Switch the encoder to `mozjpeg-rs` (`Encoder::progressive_balanced()` or `max_compression()`,
   `.trellis(TrellisConfig::default())`), keep `+simd128`; measure file size and encode time against
   `jpeg-encoder` on real images before committing (trellis is CPU-heavy; libjpeg-turbo measured 17-40x on C,
   mozjpeg-rs claims parity with C).
2. If exact C mozjpeg output or its full option set (multipass trellis, arithmetic) is required, load
   `@jsquash/jpeg` next to the Rust module and pass RGBA from JS. Do not try to link C mozjpeg into the
   wasm-bindgen module.
3. Otherwise keep `jpeg-encoder`.

## Sources

- https://github.com/kornelski/mozjpeg-sys/blob/main/src/build.rs
- https://github.com/kornelski/mozjpeg-sys/blob/main/Cargo.toml
- https://github.com/kornelski/mozjpeg-sys/blob/main/README.md
- https://github.com/ImageOptim/mozjpeg-rust/blob/main/README.md
- https://github.com/ImageOptim/mozjpeg-rust/blob/main/Cargo.toml
- https://github.com/ImageOptim/mozjpeg-rust/blob/main/src/errormgr.rs
- https://github.com/ImageOptim/mozjpeg-rust/issues/11
- https://github.com/rust-lang/libc/blob/main/src/lib.rs
- https://docs.rs/cc/latest/cc/
- https://github.com/rust-lang/cc-rs/blob/main/src/lib.rs
- https://github.com/WebAssembly/wasi-sdk/releases
- https://github.com/WebAssembly/wasi-sdk/blob/main/SetjmpLongjmp.md
- https://github.com/WebAssembly/wasi-libc/blob/main/README.md
- https://github.com/WebAssembly/wasi-libc/blob/main/libc-top-half/musl/include/setjmp.h
- https://github.com/WebAssembly/wasi-libc/pull/467
- https://archlinux.org/packages/extra/any/wasi-libc/files/
- https://doc.rust-lang.org/nightly/rustc/platform-support.html
- https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-unknown-unknown.html
- https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-wasip1.html
- https://doc.rust-lang.org/nightly/rustc/platform-support/wasm32-unknown-emscripten.html
- https://blog.rust-lang.org/2025/04/04/c-abi-changes-for-wasm32-unknown-unknown/
- https://wasm-bindgen.github.io/wasm-bindgen/reference/rust-targets.html
- https://wasm-bindgen.github.io/wasm-bindgen/reference/emscripten.html
- https://github.com/wasm-bindgen/wasm-bindgen/blob/main/CHANGELOG.md
- https://github.com/wasm-bindgen/wasm-bindgen/issues/3421
- https://github.com/wasm-bindgen/wasm-bindgen/issues/3454
- https://github.com/wasm-bindgen/wasm-bindgen/issues/2317
- https://github.com/wasm-bindgen/wasm-bindgen/issues/5237
- https://github.com/wasm-bindgen/wasm-bindgen/pull/4443
- https://github.com/wasm-bindgen/wasm-bindgen/pull/5175
- https://github.com/wasm-bindgen/wasm-pack/pull/1583
- https://github.com/rustwasm/wasm-pack/blob/master/src/command/build.rs
- https://github.com/bjorn3/browser_wasi_shim/blob/main/README.md
- https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/mozjpeg/Makefile
- https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/cpp.Dockerfile
- https://github.com/GoogleChromeLabs/squoosh/blob/dev/codecs/mozjpeg/enc/mozjpeg_enc.cpp
- https://opensource.googleblog.com/2024/04/introducing-jpegli-new-jpeg-coding-library.html
- https://crates.io/crates/jpegli
- https://lib.rs/crates/jpegli-rs
- https://lib.rs/crates/zenjpeg
- https://crates.io/api/v1/crates/zenjpeg
- https://crates.io/api/v1/crates/mozjpeg-rs
- https://github.com/imazen/mozjpeg-rs/blob/main/README.md
- https://github.com/imazen/mozjpeg-rs/blob/main/DIVERGENCES.md
- https://github.com/imazen/mozjpeg-rs/blob/main/Cargo.toml
- https://docs.rs/mozjpeg-rs/latest/mozjpeg_rs/struct.Encoder.html
- https://github.com/vstroebel/jpeg-encoder/blob/main/README.md
- https://docs.rs/jpeg-encoder/latest/jpeg_encoder/struct.Encoder.html
- https://crates.io/api/v1/crates/jpeg-encoder
- https://docs.rs/image/latest/image/codecs/jpeg/struct.JpegEncoder.html
- https://github.com/etemesi254/zune-image/blob/dev/README.md
- https://libjpeg-turbo.org/About/Mozjpeg
- https://github.com/libjpeg-turbo/libjpeg-turbo/blob/main/ChangeLog.md
- https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/README.md
- https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/meta.ts
- https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/encode.ts
- https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/codec/Makefile
- https://github.com/jamsinclair/jSquash/blob/main/packages/jpeg/codec/LICENSE.codec.md
- https://github.com/jamsinclair/jSquash/blob/main/tools/build-cpp.sh
- https://github.com/jamsinclair/jSquash/blob/main/examples/with-node/index.js
- https://github.com/jamsinclair/jSquash/blob/main/examples/with-deno/index.js
- https://unpkg.com/@jsquash/jpeg@1.6.0/package.json
- Secondary: https://packagegalaxy.com/javascript/@neslinesli93/mozjpeg-wasm
