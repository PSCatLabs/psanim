/*
 * The C smoke test for the static library: `scripts/ffi_smoke.sh` builds
 * and runs it (CI does, on Linux and macOS).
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

#include "psanim.h"

static int failures = 0;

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
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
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

    const char *names = psanim_catalog_names();
    CHECK(strstr(names, "clock-digital") != NULL, "catalog names: %s", names);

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

    /* A second handle at once, on its own thread. */
    psanim_movie *g = psanim_new();
    psanim_options o;
    memset(&o, 0, sizeof o);
    o.scale = 0.1;
    CHECK(psanim_load_entry(g, "spinner", &o) == 0, "spinner: %s", psanim_error_text(g));
    CHECK(psanim_render(g, 0.5) == 0, "spinner render: %s", psanim_error_text(g));
    CHECK(psanim_width(g) > 0, "spinner width");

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

    /* The first handle is unaffected. */
    CHECK(psanim_render(h, 2.0) == 0, "render again: %s", psanim_error_text(h));
    psanim_close(g);
    psanim_close(h);

    if (failures) {
        fprintf(stderr, "%d check(s) failed\n", failures);
        return 1;
    }
    printf("ffi smoke: ok (clock %ux%u, %zu pixels drawn)\n", w, ht, opaque);
    return 0;
}
