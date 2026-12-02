// C ABI around jpegli's libjpeg-style encoder. libjpeg reports fatal errors through
// error_exit, which must not return; it throws here and is caught before crossing into Rust.
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <stdexcept>

#include "lib/jpegli/encode.h"

namespace {

[[noreturn]] void throw_error(j_common_ptr cinfo) {
  char msg[JMSG_LENGTH_MAX];
  (*cinfo->err->format_message)(cinfo, msg);
  throw std::runtime_error(msg);
}

void copy_error(const char* msg, char* err, size_t err_len) {
  if (err_len == 0) return;
  std::strncpy(err, msg, err_len - 1);
  err[err_len - 1] = '\0';
}

}  // namespace

extern "C" {

// Returns 0 on success; *out must then be released with jpegli_shim_free.
int jpegli_shim_encode(const uint8_t* pixels, uint32_t width, uint32_t height, int channels,
                       int quality, int progressive, int subsample_420, uint8_t** out,
                       unsigned long* out_len, char* err, size_t err_len) {
  jpeg_compress_struct cinfo;
  jpeg_error_mgr jerr;
  cinfo.err = jpegli_std_error(&jerr);
  jerr.error_exit = throw_error;
  *out = nullptr;
  *out_len = 0;
  bool created = false;
  try {
    jpegli_create_compress(&cinfo);
    created = true;
    jpegli_mem_dest(&cinfo, out, out_len);
    cinfo.image_width = width;
    cinfo.image_height = height;
    cinfo.input_components = channels;
    cinfo.in_color_space = channels == 1 ? JCS_GRAYSCALE : JCS_RGB;
    jpegli_set_defaults(&cinfo);
    jpegli_set_quality(&cinfo, quality, TRUE);
    jpegli_set_progressive_level(&cinfo, progressive ? 2 : 0);
    if (channels == 3) {
      int f = subsample_420 ? 2 : 1;
      cinfo.comp_info[0].h_samp_factor = f;
      cinfo.comp_info[0].v_samp_factor = f;
      for (int c = 1; c < 3; ++c) {
        cinfo.comp_info[c].h_samp_factor = 1;
        cinfo.comp_info[c].v_samp_factor = 1;
      }
    }
    jpegli_start_compress(&cinfo, TRUE);
    const size_t stride = size_t(width) * channels;
    while (cinfo.next_scanline < cinfo.image_height) {
      JSAMPROW row = const_cast<JSAMPROW>(pixels + cinfo.next_scanline * stride);
      jpegli_write_scanlines(&cinfo, &row, 1);
    }
    jpegli_finish_compress(&cinfo);
    jpegli_destroy_compress(&cinfo);
    return 0;
  } catch (const std::exception& e) {
    copy_error(e.what(), err, err_len);
  } catch (...) {
    copy_error("jpegli: unknown error", err, err_len);
  }
  if (created) jpegli_destroy_compress(&cinfo);
  std::free(*out);
  *out = nullptr;
  *out_len = 0;
  return 1;
}

void jpegli_shim_free(uint8_t* p) { std::free(p); }

}  // extern "C"
