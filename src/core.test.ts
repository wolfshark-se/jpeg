import { assertEquals, assertInstanceOf, assertThrows } from "jsr:@std/assert@1";
import {
  DEFAULTS,
  fromBackendError,
  ImageError,
  packOptions,
  parseResult,
  type RawInput,
  toCall,
  withBilateral,
  withChroma,
  withFit,
  withGrayscale,
  withMedian,
  withQuality,
} from "./core.ts";

const code = (fn: () => unknown) => (assertThrows(fn, ImageError) as ImageError).code;

Deno.test("settings are immutable and derived presets leave the base untouched", () => {
  const base = withFit(DEFAULTS, 1200);
  const thumb = withGrayscale(withFit(base, 200, 100, "box"));
  assertEquals([base.maxWidth, base.maxHeight, base.resizeFilter, base.grayscale], [
    1200,
    0,
    "lanczos3",
    false,
  ]);
  assertEquals([thumb.maxWidth, thumb.maxHeight, thumb.resizeFilter, thumb.grayscale], [
    200,
    100,
    "box",
    true,
  ]);
  assertEquals(Object.isFrozen(thumb), true);
});

Deno.test("fit keeps the resize filter when omitted", () => {
  assertEquals(withFit(withFit(DEFAULTS, 10, 0, "nearest"), 20).resizeFilter, "nearest");
});

Deno.test("invalid options throw invalid-option eagerly", () => {
  assertEquals(code(() => withQuality(DEFAULTS, 0)), "invalid-option");
  assertEquals(code(() => withQuality(DEFAULTS, 101)), "invalid-option");
  assertEquals(code(() => withQuality(DEFAULTS, 50.5)), "invalid-option");
  assertEquals(code(() => withFit(DEFAULTS, -1)), "invalid-option");
  assertEquals(code(() => withFit(DEFAULTS, 10, 0, "cubic" as never)), "invalid-option");
  assertEquals(code(() => withMedian(DEFAULTS, 0)), "invalid-option");
  assertEquals(code(() => withBilateral(DEFAULTS, { sigmaSpace: 0 })), "invalid-option");
  assertEquals(code(() => withBilateral(DEFAULTS, { radius: 1.5 })), "invalid-option");
  assertEquals(code(() => withChroma(DEFAULTS, "422" as never)), "invalid-option");
});

Deno.test("packOptions matches the Rust ABI order and defaults", () => {
  assertEquals([...packOptions(DEFAULTS)], [0, 0, 4, 0, 0, 2, 25, 0, 80, 0, 0, 1]);
  const s = withChroma(
    withBilateral(withFit(DEFAULTS, 640, 480, "catmull-rom"), { sigmaColor: 10, beforeResize: true }),
    "444",
  );
  assertEquals([...packOptions(s)], [640, 480, 3, 2, 0, 2, 10, 1, 80, 0, 0, 0]);
  assertEquals([...packOptions(withMedian(DEFAULTS, 3))].slice(3, 8), [1, 3, 2, 25, 0]);
});

Deno.test("encoded input is detected by magic bytes", () => {
  const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0]);
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0]);
  assertEquals(toCall(jpeg), { kind: "encoded", bytes: jpeg });
  assertEquals(toCall(png).kind, "encoded");
  assertEquals(code(() => toCall(new Uint8Array([1, 2, 3, 4]))), "unsupported-format");
});

Deno.test("raw input maps to format codes and defaults bits to 8", () => {
  const pixels = new Uint8Array(12);
  assertEquals(toCall({ pixels, width: 2, height: 2, format: "rgb" }), {
    kind: "raw",
    pixels,
    width: 2,
    height: 2,
    format: 1,
    bits: 8,
    palette: undefined,
  });
  const palette = new Uint8Array([0, 0, 0, 255, 255, 255]);
  const call = toCall({
    pixels: new Uint8Array(2),
    width: 8,
    height: 2,
    format: "indexed",
    bits: 1,
    palette,
  });
  assertEquals(call.kind === "raw" && [call.format, call.bits, call.palette], [3, 1, palette]);
});

Deno.test("invalid raw input throws invalid-input", () => {
  const raw = (r: Record<string, unknown>) =>
    code(() => toCall({ pixels: new Uint8Array(16), width: 2, height: 2, format: "rgb", ...r } as RawInput));
  assertEquals(raw({ pixels: new Uint8Array(11) }), "invalid-input");
  assertEquals(raw({ width: 0 }), "invalid-input");
  assertEquals(raw({ height: 1.5 }), "invalid-input");
  assertEquals(raw({ format: "cmyk" }), "invalid-input");
  assertEquals(raw({ bits: 4 }), "invalid-input");
  assertEquals(raw({ format: "gray", bits: 3 }), "invalid-input");
  assertEquals(raw({ format: "indexed", bits: 8 }), "invalid-input");
  assertEquals(raw({ format: "indexed", bits: 8, palette: new Uint8Array(4) }), "invalid-input");
  assertEquals(raw({ pixels: [1, 2] as never }), "invalid-input");
  assertEquals(code(() => toCall(null as never)), "invalid-input");
});

Deno.test("1-bit gray rows are byte padded when checking buffer size", () => {
  assertEquals(
    toCall({ pixels: new Uint8Array(2), width: 9, height: 1, format: "gray", bits: 1 }).kind,
    "raw",
  );
  assertEquals(
    code(() => toCall({ pixels: new Uint8Array(3), width: 9, height: 2, format: "gray", bits: 1 })),
    "invalid-input",
  );
});

Deno.test("parseResult reads the header and copies the JPEG bytes", () => {
  const out = new Uint8Array([9, 0x10, 0x05, 0, 0, 0, 0x03, 0, 0, 1, 0xff, 0xd8]).subarray(1);
  const r = parseResult(out);
  assertEquals([r.width, r.height, r.channels, [...r.bytes]], [0x510, 0x300, 1, [0xff, 0xd8]]);
  assertEquals(r.bytes.byteOffset, 0);
});

Deno.test("backend errors map to codes by prefix", () => {
  const input = fromBackendError(new Error("input: pixel buffer too small"));
  assertEquals([input.code, input.message], ["invalid-input", "pixel buffer too small"]);
  assertInstanceOf(input.cause, Error);
  assertEquals(fromBackendError(new Error("decode: bad png")).code, "unsupported-format");
  assertEquals(fromBackendError(new Error("boom")).code, "internal");
  const own = new ImageError("invalid-option", "x");
  assertEquals(fromBackendError(own), own);
});
