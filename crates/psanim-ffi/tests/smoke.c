/*
 * The C smoke test for the static library: `scripts/ffi_smoke.sh` builds
 * and runs it (CI does, on Linux and macOS), and `scripts/ffi_smoke.ps1`
 * with MSVC on Windows (CI does).
 *
 *   smoke                 open the catalog's digital clock with params,
 *                         render t=1, check size and pixels, an error
 *                         path, two handles at once, close
 *   smoke bench N         render N frames of the clock at menu-bar 2x
 *                         height (44 px) and print the time per frame
 *   smoke frame FILE      write the t=1 frame as a PAM (RGBA) image
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#ifdef _WIN32
#include <windows.h>
#endif

#include "psanim.h"

static int failures = 0;

/* Every function in the header, so a missing export fails the link. */
static void *const exported[] = {
    (void *)psanim_version,      (void *)psanim_new,           (void *)psanim_close,
    (void *)psanim_param,        (void *)psanim_param_json,    (void *)psanim_load,
    (void *)psanim_load_entry,
    (void *)psanim_unload,       (void *)psanim_render,        (void *)psanim_set_signal,
    (void *)psanim_record_signal, (void *)psanim_event,        (void *)psanim_clear_events,
    (void *)psanim_width,        (void *)psanim_height,        (void *)psanim_pixels,
    (void *)psanim_copy_pixels,  (void *)psanim_meta,          (void *)psanim_error,
    (void *)psanim_error_text,   (void *)psanim_output,        (void *)psanim_last_steps,
    (void *)psanim_poisoned,     (void *)psanim_catalog_names, (void *)psanim_catalog_source,
    (void *)psanim_stuck_threads, (void *)psanim_unchanged,      (void *)psanim_frame_reads,
    (void *)psanim_set_signal_bank, (void *)psanim_record_signal_bank, (void *)psanim_set_text,
    (void *)psanim_sounds,       (void *)psanim_hits,
    (void *)psanim_voice_names,  (void *)psanim_voice,         (void *)psanim_voice_free,
    (void *)psanim_voice_error,
};

#define CHECK(cond, ...)                                                   \
    do {                                                                   \
        if (!(cond)) {                                                     \
            fprintf(stderr, "FAIL %s:%d: %s: ", __FILE__, __LINE__, #cond); \
            fprintf(stderr, __VA_ARGS__);                                  \
            fprintf(stderr, "\n");                                         \
            failures++;                                                    \
        }                                                                  \
    } while (0)

static double seconds(void) {
#ifdef _WIN32
    LARGE_INTEGER freq, now;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&now);
    return (double)now.QuadPart / (double)freq.QuadPart;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
#endif
}

/* The clock at the menu bar's height on a 2x screen: 22 pt, 44 px. */
static psanim_movie *open_clock(void) {
    psanim_movie *h = psanim_new();
    if (!h) {
        fprintf(stderr, "FAIL: psanim_new returned NULL\n");
        exit(1);
    }
    psanim_param(h, "Start", "12:34:56");
    psanim_param(h, "Theme", "amber");
    psanim_options o;
    memset(&o, 0, sizeof o);
    o.height = 44;
    o.timeout_ms = 5000;
    if (psanim_load_entry(h, "clock-digital", &o) != 0) {
        fprintf(stderr, "FAIL: load clock-digital: %s\n", psanim_error_text(h));
        exit(1);
    }
    return h;
}

static int bench(int n) {
    psanim_movie *h = open_clock();
    /* One frame first: the fonts and the first frame's setup. */
    psanim_render(h, 0.0);
    double t0 = seconds();
    for (int i = 0; i < n; i++) {
        if (psanim_render(h, 1.0 + i / 30.0) != 0) {
            fprintf(stderr, "FAIL: render: %s\n", psanim_error_text(h));
            return 1;
        }
    }
    double dt = seconds() - t0;
    printf("%ux%u: %d frames, %.3f ms per frame\n", psanim_width(h), psanim_height(h), n,
           dt * 1000.0 / n);
    psanim_close(h);
    return 0;
}

static int write_frame(const char *path) {
    psanim_movie *h = open_clock();
    if (psanim_render(h, 1.0) != 0) {
        fprintf(stderr, "FAIL: render: %s\n", psanim_error_text(h));
        return 1;
    }
    size_t len = 0;
    const uint8_t *px = psanim_pixels(h, &len);
    FILE *f = fopen(path, "wb");
    if (!f) {
        perror(path);
        return 1;
    }
    fprintf(f, "P7\nWIDTH %u\nHEIGHT %u\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
            psanim_width(h), psanim_height(h));
    fwrite(px, 1, len, f);
    fclose(f);
    psanim_close(h);
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 3 && strcmp(argv[1], "bench") == 0) {
        return bench(atoi(argv[2]));
    }
    if (argc == 3 && strcmp(argv[1], "frame") == 0) {
        return write_frame(argv[2]);
    }
    printf("psanim %s\n", psanim_version());
    for (size_t i = 0; i < sizeof exported / sizeof exported[0]; i++) {
        CHECK(exported[i] != NULL, "export %zu", i);
    }
    CHECK(psanim_catalog_source("clock-digital") != NULL, "catalog source");
    CHECK(psanim_stuck_threads() == 0, "stuck threads");

    const char *names = psanim_catalog_names();
    CHECK(strstr(names, "clock-digital") != NULL, "catalog names: %s", names);

    /* A built-in voice: 0.45 s of thud at 48 kHz, loudest at -1 dBFS. */
    CHECK(strstr(psanim_voice_names(), "thud") != NULL, "voice names: %s", psanim_voice_names());
    size_t nvoice = 0;
    float *thud = psanim_voice("thud", "{\"Gain\":1,\"Pan\":0}", 48000, &nvoice);
    CHECK(thud != NULL && nvoice == (size_t)21600, "thud: %zu samples, %s", nvoice, psanim_voice_error());
    float loudest = 0;
    for (size_t i = 0; thud && i < nvoice; i++) {
        float a = thud[i] < 0 ? -thud[i] : thud[i];
        if (a > loudest) loudest = a;
    }
    CHECK(loudest > 0.89f && loudest <= 1.0f, "thud peak %f", (double)loudest);
    psanim_voice_free(thud, nvoice);
    CHECK(psanim_voice("boing", NULL, 48000, &nvoice) == NULL && nvoice == 0, "unknown voice");
    CHECK(strstr(psanim_voice_error(), "boing") != NULL, "voice error: %s", psanim_voice_error());

    /* The catalog's digital clock, with params, at 44 px high. */
    psanim_movie *h = open_clock();
    const char *meta = psanim_meta(h);
    CHECK(strstr(meta, "\"pixel_height\":44") != NULL, "meta: %s", meta);
    CHECK(psanim_render(h, 1.0) == 0, "render: %s", psanim_error_text(h));
    uint32_t w = psanim_width(h), ht = psanim_height(h);
    CHECK(w == 132 && ht == 44, "size %ux%u", w, ht);
    size_t len = 0;
    const uint8_t *px = psanim_pixels(h, &len);
    CHECK(px != NULL && len == (size_t)w * ht * 4, "pixels %zu bytes", len);
    size_t opaque = 0, lit = 0;
    for (size_t i = 0; px && i + 3 < len; i += 4) {
        if (px[i + 3] > 0) opaque++;
        /* The amber theme's lit segments: strong red, some green. */
        if (px[i + 3] > 200 && px[i] > 200 && px[i + 1] > 100) lit++;
    }
    CHECK(opaque > len / 8, "only %zu of %zu pixels drawn", opaque, len / 4);
    CHECK(lit > 50, "only %zu lit pixels", lit);
    uint8_t *copy = malloc(len);
    CHECK(psanim_copy_pixels(h, copy, len) == len && memcmp(copy, px, len) == 0, "copy");
    free(copy);
    CHECK(psanim_error(h)[0] == '\0', "error after success: %s", psanim_error(h));
    /* The clock reads its start and the movie's time: the same moment is
     * the same picture, a second later is not. */
    CHECK(psanim_unchanged(h, 1.0) == 1, "unchanged at the same time");
    CHECK(psanim_unchanged(h, 2.0) == 0, "changed a second later");
    CHECK(psanim_unchanged(NULL, 1.0) == -1, "unchanged on a null handle");
    /* What that frame read: the clock, and no pointer. */
    const char *reads = psanim_frame_reads(h);
    CHECK(strstr(reads, "\"time\":true") != NULL, "reads: %s", reads);
    CHECK(strstr(reads, "mousex") == NULL && strstr(reads, "click") == NULL, "reads: %s", reads);
    CHECK(psanim_frame_reads(NULL)[0] == '\0', "reads on a null handle");
    /* The clock makes no sound. */
    CHECK(strcmp(psanim_sounds(h), "[]") == 0, "sounds: %s", psanim_sounds(h));
    CHECK(strcmp(psanim_sounds(NULL), "[]") == 0, "sounds on a null handle");
    /* The clock names no regions. */
    CHECK(strcmp(psanim_hits(h, 10.0, 10.0), "[]") == 0, "hits: %s", psanim_hits(h, 10.0, 10.0));
    CHECK(strcmp(psanim_hits(NULL, 10.0, 10.0), "[]") == 0, "hits on a null handle");

    /* A second handle at once, on its own thread. */
    psanim_movie *g = psanim_new();
    psanim_options o;
    memset(&o, 0, sizeof o);
    o.scale = 0.1;
    CHECK(psanim_load_entry(g, "spinner", &o) == 0, "spinner: %s", psanim_error_text(g));
    CHECK(psanim_render(g, 0.5) == 0, "spinner render: %s", psanim_error_text(g));
    CHECK(psanim_width(g) > 0, "spinner width");

    /* A visualizer placed by name, as the showcase does: compiled in, so
     * the library reads no file for it. */
    CHECK(psanim_load(g, "<< /Size [36 18] /Duration 4 >> animation /b /viz-bars component"
                         " /scene { /b << /After /run >> place } def", NULL) == 0,
          "viz-bars: %s", psanim_error_text(g));
    CHECK(psanim_render(g, 70.0) == 0, "viz-bars render: %s", psanim_error_text(g));

    /* An error: a source that does not parse, then a frame that fails. */
    CHECK(psanim_load(g, "<< /Size [8 8 >> animation", NULL) == 1, "bad source loaded");
    const char *err = psanim_error(g);
    CHECK(strstr(err, "\"kind\"") != NULL, "error json: %s", err);
    printf("bad source: %s\n", psanim_error_text(g));
    CHECK(psanim_render(g, 0.0) == 1, "render with no movie");
    CHECK(psanim_load(g, "<< /Size [8 8] >> animation /scene { nosuchword } def", NULL) == 0,
          "load: %s", psanim_error_text(g));
    CHECK(psanim_render(g, 0.0) == 1, "a frame that fails");
    CHECK(strstr(psanim_error(g), "nosuchword") != NULL, "error: %s", psanim_error(g));
    CHECK(psanim_load_entry(g, "no-such-entry", NULL) == 1, "missing entry");
    CHECK(strstr(psanim_error(g), "nocatalog") != NULL, "error: %s", psanim_error(g));
    CHECK(psanim_render(NULL, 0.0) == -1, "null handle");

    /* Inputs, output and the poison flag on the first handle, which the
     * errors above did not touch. */
    CHECK(psanim_set_signal(h, "clock", 45296.0) == 0, "signal");
    CHECK(psanim_record_signal(h, "cpu", 0.5, 0.25) == 0, "record");
    const double bands[3] = {0.25, 0.5, 1.0};
    CHECK(psanim_set_signal_bank(h, "audio.band", bands, 3) == 0, "signal bank");
    CHECK(psanim_record_signal_bank(h, "audio.band", 0.5, bands, 3) == 0, "record bank");
    CHECK(psanim_set_signal_bank(h, "audio.band", NULL, 0) == 0, "empty bank");
    CHECK(psanim_set_signal_bank(h, "audio.band", NULL, 3) == 1, "null values");
    CHECK(psanim_set_text(h, "agents.label.0", "Find the feed code") == 0, "text");
    CHECK(psanim_set_text(h, "agents.label.0", NULL) == 0, "text forgotten");
    CHECK(psanim_set_text(h, "agents.label.0", "\xff") == 1, "text not UTF-8");
    CHECK(psanim_event(h, "click", 0.5) == 0, "event");
    CHECK(psanim_clear_events(h, "click") == 0, "clear events");
    CHECK(psanim_render(h, 2.0) == 0, "render again: %s", psanim_error_text(h));
    CHECK(psanim_output(h)[0] == '\0', "output: %s", psanim_output(h));
    CHECK(psanim_poisoned(h) == 0, "poisoned");
    CHECK(psanim_last_steps(h) >= 0.0, "steps");
    CHECK(psanim_unload(h) == 0, "unload");
    CHECK(psanim_pixels(h, &len) == NULL && len == 0, "pixels after unload");
    CHECK(psanim_render(h, 2.0) == 1, "render after unload");
    psanim_close(g);
    psanim_close(h);

    if (failures) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ffi smoke: ok (clock %ux%u, %zu pixels drawn)\n", w, ht, opaque);
    return 0;
}
