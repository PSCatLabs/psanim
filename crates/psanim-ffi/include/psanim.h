/*
 * psanim.h: psanim as a native static library (crates/psanim-ffi).
 *
 * Written by hand; `crates/psanim-ffi/tests/header.rs` fails if it and the
 * Rust signatures in `src/lib.rs` disagree.
 *
 * Experimental (docs/STABILITY.md): the functions, constants, the options
 * struct and the error kinds may change in any release until this ABI has
 * users outside the psanim repository.
 *
 * The same operations as the browser build (crates/psanim-wasm), by
 * handle: a process can hold many movies.
 *
 * Threads. Each handle owns a worker thread; its movie lives and dies
 * there. A call blocks until the worker answers, so a handle may be used
 * from any thread, one call at a time (calls on different handles run in
 * parallel). Pointers into the handle: the pixels and the meta stay valid
 * until the next psanim_load, psanim_load_entry, psanim_render,
 * psanim_unload or psanim_close; the error strings until the next call
 * that returns an int32_t status; the output until the next psanim_output
 * or psanim_close. The getters (size, pixels, copy, meta, error)
 * invalidate nothing. The static strings (version, catalog) live for the process.
 *
 * Budgets. A load and each later call have a wall-clock budget
 * (`timeout_ms`, 5000 ms unless set). Past it the call returns 1 with an
 * error of kind `limitexceeded` (the engine's own limit) or `interrupt`
 * (raised by the library a moment later); the movie still works. If the
 * engine is stuck in native work and answers neither, the error is of
 * kind `timeout` and the movie is dropped (load it again). The longest a
 * call can block is about the budget plus 0.5 s. An abandoned thread
 * keeps running until its work ends (psanim_stuck_threads counts them).
 * Bound: across the process, at most PSANIM_MAX_BUSY_THREADS worker
 * threads are running a call with a budget or abandoned and still
 * running; a call that would pass it is not run and fails with kind
 * `busy` (try again later). Calls with no budget (timeout_ms below 0)
 * are not counted and are never abandoned. A load refused this way still
 * discards the handle's previous movie (a render then fails with kind
 * `nomovie`), and a psanim_unload refused this way returns 0 and frees the
 * movie shortly after it returns, on the thread it ran on, which is then
 * retired. A refused call starts no thread.
 *
 * Panics. None crosses this boundary. An engine panic is an error of kind
 * `panic`; the movie is poisoned (`psanim_poisoned`), every render returns
 * that error, and the next load starts on a fresh thread.
 *
 * Sandbox. A program reads only the interpreter's built-in libraries (no
 * file on disk), writes nothing, and has no network and no wall clock:
 * the time comes from the host, as a render time or a signal. `realtime`
 * and `usertime` read the movie's time in milliseconds (1500 at t=1.5),
 * natively and in the browser alike.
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

/* Worker threads, across the process, running a call with a budget or
 * abandoned and still running, past which a call fails with kind `busy`. */
#define PSANIM_MAX_BUSY_THREADS 64

/* A movie handle: opaque. */
typedef struct psanim_movie psanim_movie;

/* How a movie is loaded. All zeros (or a null pointer) is the default. */
typedef struct psanim_options {
    double scale;           /* output pixels per canvas unit; 0 to size by width or height */
    uint32_t width;         /* output width in pixels, when scale is 0 */
    uint32_t height;        /* output height in pixels, when scale and width are 0 */
    double max_steps;       /* interpreter steps for setup and each frame; 0 for no cap */
    double timeout_ms;      /* wall-clock budget per call; 0 for 5000, below 0 or infinite for none */
    uint32_t premultiplied; /* 1 for premultiplied RGBA pixels, 0 for straight */
} psanim_options;

/* The library's version (static). */
const char *psanim_version(void);

/* A new handle with no movie, or NULL if no thread could be started. */
psanim_movie *psanim_new(void);

/* Drop the movie and free the handle. Does not wait past a short deadline. */
void psanim_close(psanim_movie *h);

/* A value for the program's `/name default param` at the next load only:
 * a number if it parses as one, else text (never a literal like --param's
 * [1 2 3]). */
int32_t psanim_param(psanim_movie *h, const char *name, const char *value);

/* A value for the program's `/name default param` at the next load only,
 * as JSON: an array, an object (a dictionary with name keys), a string
 * (text), a number, true, false or null. Nothing in it is run. Returns 1
 * with an error of kind `param` (and drops the values given so far) when
 * it is not JSON or is too large (1 MiB, 32 levels, 100 000 values). */
int32_t psanim_param_json(psanim_movie *h, const char *name, const char *json);

/* Load a program, replacing the handle's movie. opts may be NULL. A load
 * the library runs and that fails, or is refused with kind `busy`, leaves
 * no movie; a bad argument (a NULL or non-UTF-8 string) fails first and
 * leaves the handle as it was. */
int32_t psanim_load(psanim_movie *h, const char *source, const psanim_options *opts);

/* Load the catalog entry `name` (e.g. "clock-digital"). */
int32_t psanim_load_entry(psanim_movie *h, const char *name, const psanim_options *opts);

/* Drop the movie and its pixels; the handle stays usable. */
int32_t psanim_unload(psanim_movie *h);

/* Render the moment `time` seconds in; then psanim_pixels holds
 * width * height * 4 bytes of RGBA, rows top to bottom. */
int32_t psanim_render(psanim_movie *h, double time);

/* 1 when rendering `time` now, with the inputs as they are, would draw
 * exactly the picture psanim_pixels holds from the last render (the frame
 * read no clock, or this is the same time, or a time within its
 * `steadyfor` promise, and no signal or event it read changed), so a host can keep that picture and skip the render. 0 when it
 * would not, or the library cannot tell (nothing rendered, the last render
 * failed, a poisoned movie, a busy worker); -1 for a NULL handle. Runs no
 * PostScript and leaves the error strings alone. Set the frame's signals
 * first, then ask. */
int32_t psanim_unchanged(psanim_movie *h, double time);

/* The names of the hit regions (`hitregion` in the movie) of the picture
 * psanim_pixels holds that contain the point (x, y), as a JSON array of
 * strings, topmost first, each once: ["ok"]. The point is in canvas units
 * with y up, the space of the mousex and mousey signals. "[]" when none
 * does, before the first render, after a failed one, for a poisoned movie,
 * a busy worker or a NULL handle. Runs no PostScript and leaves the error
 * strings alone. Valid until the next call to it on the handle, or close. */
const char *psanim_hits(psanim_movie *h, double x, double y);

/* Inputs for the frames rendered from now on. */
int32_t psanim_set_signal(psanim_movie *h, const char *name, double value);
int32_t psanim_record_signal(psanim_movie *h, const char *name, double t, double value);
int32_t psanim_event(psanim_movie *h, const char *name, double t);
int32_t psanim_clear_events(psanim_movie *h, const char *name);

/* A text signal, read by the program with `/name (default) textsignal`:
 * UTF-8, cut to at most 256 bytes at a character's boundary, and only
 * ever data to the program. A NULL text forgets it, so the word gives its
 * default. 1 (an argument error) for text that is not UTF-8. */
int32_t psanim_set_text(psanim_movie *h, const char *name, const char *text);

/* A bank of signals in one call: values[k] becomes the signal prefix.k,
 * read by the program with `/prefix n signalbank` (the audio bands are the
 * bank "audio.band", docs/audio.md). n is at most 1024; values may be NULL
 * when n is 0. The record form keeps earlier readings, as
 * psanim_record_signal does, up to a million samples for the whole bank. */
int32_t psanim_set_signal_bank(psanim_movie *h, const char *prefix, const double *values, size_t n);
int32_t psanim_record_signal_bank(psanim_movie *h, const char *prefix, double t, const double *values, size_t n);

/* The last rendered frame: size, and its pixels (straight RGBA unless the
 * load asked for premultiplied); a failed render keeps the last good one.
 * psanim_pixels sets *len (if len is not NULL) and is NULL before a first
 * frame; psanim_copy_pixels copies into buf when cap is large enough and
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

/* Interpreter steps the last frame took (when a step cap is set); 0 after
 * a render that ran no frame (a refused one, a poisoned or missing movie). */
double psanim_last_steps(psanim_movie *h);

/* What the last frame drawn read of its inputs, as JSON:
 * {"time":bool,"signals":[names],"events":[names],"texts":[names],"complete":bool}; time
 * is a read of the clock, complete false when the frame read more than
 * the engine keeps track of. Empty when the last render drew nothing (none
 * yet, a failed one, after a load or unload). Valid until the next render,
 * load, unload or close. A host can tell from it whether a movie uses an
 * input at all (a desktop widget that reads no pointer). */
const char *psanim_frame_reads(psanim_movie *h);

/* The sounds the last frame drawn made (`sound` in a simulation's step or
 * a persistent movie's scene), oldest first, as a JSON array:
 * [{"t":0.5,"name":"thud","opts":{"Gain":0.5,"Pitch":660},"catchup":false}]
 * t is the movie time of the tick that made it; opts holds only the keys
 * given (Gain 0..1, Pitch and From 20..20000 Hz, Length 0.02..10 s, Hold
 * 0..10 s, Pan -1..1: the built-in voices' keys); catchup is true for a
 * tick run only to catch up (run again after a seek back, or run by the
 * first or a backward frame to reach the frame one interval before it),
 * which a host drops. "[]" when the last render drew
 * nothing (none yet, a failed or refused one, after a load or unload): a
 * failed frame leaves its ticks' sounds for the next frame that draws.
 * Valid until the next render, load, unload or close. */
const char *psanim_sounds(psanim_movie *h);

/* 1 if a panic in the engine stopped the movie, else 0. */
int32_t psanim_poisoned(psanim_movie *h);

/* Abandoned worker threads still running (see Budgets above). */
size_t psanim_stuck_threads(void);

/* The catalog: entry names one per line, and an entry's source, NULL if
 * there is none (static strings). */
const char *psanim_catalog_names(void);
const char *psanim_catalog_source(const char *name);

/* The built-in voices (docs/audio.md, "Built-in voices"), with no handle
 * and no PostScript. psanim_voice_names: their names, one per line (a
 * static string). psanim_voice: the samples of the voice `name`, mono
 * floats from -1 to 1 at `rate` samples a second (8000 to 192000), the
 * sound starting at the first sample and the same to the bit on every
 * platform and in the browser build; `opts_json` is NULL, "" or a JSON
 * object ({"Gain":0.5,"Pitch":660}; keys Gain, Pitch, Length, Pan, From,
 * Hold, Seed). It writes the sample count to *len and returns a buffer to free
 * with psanim_voice_free(buf, len), or NULL (and *len 0) on an error, whose
 * reason psanim_voice_error gives until the next psanim_voice on that
 * thread. Thread-safe. */
const char *psanim_voice_names(void);
float *psanim_voice(const char *name, const char *opts_json, uint32_t rate, size_t *len);
void psanim_voice_free(float *samples, size_t len);
const char *psanim_voice_error(void);

#ifdef __cplusplus
}
#endif

#endif /* PSANIM_H */
