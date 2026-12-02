// Exercises the built package (dist/index.js -> wasm). Run `deno task build` first.
import { assert, assertEquals, assertRejects } from "jsr:@std/assert@1";
import { ImageError, jpeg } from "./dist/index.js";

const isJpeg = (b: Uint8Array) => b[0] === 0xff && b[1] === 0xd8;

Deno.test("raw rgb -> resized bilateral jpeg", async () => {
  const w = 64, h = 48;
  const pixels = new Uint8Array(w * h * 3).map((_, i) => i % 251);
  const out = await jpeg().fit(32).bilateral().quality(70).run({
    pixels,
    width: w,
    height: h,
    format: "rgb",
  });
  assert(isJpeg(out.bytes));
  assertEquals([out.width, out.height, out.channels], [32, 24, 3]);
});

Deno.test("indexed 1-bit -> grayscale jpeg, then re-encode the jpeg with a derived preset", async () => {
  const gray = jpeg().grayscale();
  const palette = new Uint8Array([255, 255, 255, 0, 0, 0]);
  const pixels = new Uint8Array(8).fill(0b10101010); // 8x8, 1 bpp
  const out = await gray.run({ pixels, width: 8, height: 8, format: "indexed", bits: 1, palette });
  assert(isJpeg(out.bytes));
  assertEquals(out.channels, 1);
  const again = await gray.median(1).fit(4).run(out.bytes);
  assert(isJpeg(again.bytes));
  assertEquals([again.width, again.height, again.channels], [4, 4, 1]);
});

Deno.test("gray input stays 1 channel without grayscale()", async () => {
  const out = await jpeg().run({ pixels: new Uint8Array(16), width: 4, height: 4, format: "gray" });
  assertEquals(out.channels, 1);
});

Deno.test("errors reject with ImageError codes", async () => {
  const e = await assertRejects(
    () => jpeg().run({ pixels: new Uint8Array(3), width: 2, height: 2, format: "rgb" }),
    ImageError,
  );
  assertEquals(e.code, "invalid-input");
  // passes the magic-byte check but fails to decode in the backend
  const bad = await assertRejects(() => jpeg().run(new Uint8Array([0xff, 0xd8, 0xff, 0, 1, 2])), ImageError);
  assertEquals(bad.code, "unsupported-format");
});
