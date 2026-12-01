/*
 * psanim.h: psanim as a native static library (crates/psanim-ffi).
 *
 * Written by hand; `crates/psanim-ffi/tests/header.rs` fails if it and the
 * Rust signatures in `src/lib.rs` disagree.
 *
 * The same operations as the browser build (crates/psanim-wasm), by
 * handle: a process can hold many movies.
 *
 * Threads. Each handle owns a worker thread; its movie lives and dies
 * there. A call blocks until the worker answers, so a handle may be used
 * from any thread, one call at a time (calls on different handles run in
 * parallel). A pointer a call returns is valid until the next call on the
 * same handle; the static strings (version, catalog) live for the process.
 *
 * Budgets. A load and each later call have a wall-clock budget
 * (`timeout_ms`, 5000 ms unless set). Past it the call returns 1 with an
 * error of kind `limitexceeded` or `interrupt` (the movie still works), or,
 * if the engine is stuck in native work, of kind `timeout` (the movie is
 * dropped; load it again). The longest a call can block is about the
 * budget plus 0.5 s.
 *
 * Panics. None crosses this boundary. An engine panic is an error of kind
 * `panic`; the movie is poisoned (`psanim_poisoned`), every render returns
 * that error, and the next load starts on a fresh thread.
 *
 * Sandbox. A program reads only the interpreter's built-in libraries (no
 * file on disk), writes nothing, and has no network and no wall clock:
 * the time comes from the host, as a render time or a signal.
 *
 * Strings go in as NUL-terminated UTF-8. Return codes: 0 success, 1 an
 * error (see psanim_error), -1 a null handle.
 *
 * Link: libpsanim_ffi.a plus the platform's system libraries
 * (`scripts/ffi_smoke.sh` shows the flags).
 */
#ifndef PSANIM_H
#define PSANIM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A movie handle: opaque. */
typedef struct psanim_movie psanim_movie;

/* How a movie is loaded. All zeros (or a null pointer) is the default. */
typedef struct psanim_options {
    double scale;           /* output pixels per canvas unit; 0 to size by width or height */
    uint32_t width;         /* output width in pixels, when scale is 0 */
    uint32_t height;        /* output height in pixels, when scale and width are 0 */
    double max_steps;       /* interpreter steps for setup and each frame; 0 for no cap */
    double timeout_ms;      /* wall-clock budget per call; 0 for 5000, below 0 for none */
    uint32_t premultiplied; /* 1 for premultiplied RGBA pixels, 0 for straight */
} psanim_options;

/* The library's version (static). */
const char *psanim_version(void);

/* A new handle with no movie, or NULL if no thread could be started. */
psanim_movie *psanim_new(void);

/* Drop the movie and free the handle. Does not wait past a short deadline. */
void psanim_close(psanim_movie *h);

/* A value for the program's `/name default param` at the next load only:
 * a number if it parses as one, else text (as --param name=value). */
int32_t psanim_param(psanim_movie *h, const char *name, const char *value);

/* Load a program, replacing the handle's movie. opts may be NULL. */
int32_t psanim_load(psanim_movie *h, const char *source, const psanim_options *opts);

/* Load the catalog entry `name` (e.g. "clock-digital"). */
int32_t psanim_load_entry(psanim_movie *h, const char *name, const psanim_options *opts);

/* Drop the movie and its pixels; the handle stays usable. */
int32_t psanim_unload(psanim_movie *h);

/* Render the moment `time` seconds in; then psanim_pixels holds
 * width * height * 4 bytes of RGBA, rows top to bottom. */
int32_t psanim_render(psanim_movie *h, double time);

/* Inputs for the frames rendered from now on. */
int32_t psanim_set_signal(psanim_movie *h, const char *name, double value);
int32_t psanim_record_signal(psanim_movie *h, const char *name, double t, double value);
int32_t psanim_event(psanim_movie *h, const char *name, double t);
int32_t psanim_clear_events(psanim_movie *h, const char *name);

/* The last rendered frame: size, and its pixels (straight RGBA unless the
 * load asked for premultiplied). psanim_pixels sets *len (if len is not
 * NULL); psanim_copy_pixels copies into buf when cap is large enough and
 * returns the byte count either way. */
uint32_t psanim_width(psanim_movie *h);
uint32_t psanim_height(psanim_movie *h);
const uint8_t *psanim_pixels(psanim_movie *h, size_t *len);
size_t psanim_copy_pixels(psanim_movie *h, uint8_t *buf, size_t cap);

/* The movie's metadata as JSON (`psanim info --json`'s `movie`). */
const char *psanim_meta(psanim_movie *h);

/* The last error as JSON, and as the text the command-line tool prints;
 * both empty after a success. */
const char *psanim_error(psanim_movie *h);
const char *psanim_error_text(psanim_movie *h);

/* What the program printed since the last call (at most 64 KB). */
const char *psanim_output(psanim_movie *h);

/* Interpreter steps the last frame took (when a step cap is set). */
double psanim_last_steps(psanim_movie *h);

/* 1 if a panic in the engine stopped the movie, else 0. */
int32_t psanim_poisoned(psanim_movie *h);

/* The catalog: entry names one per line, and an entry's source, NULL if
 * there is none (static strings). */
const char *psanim_catalog_names(void);
const char *psanim_catalog_source(const char *name);

#ifdef __cplusplus
}
#endif

#endif /* PSANIM_H */
