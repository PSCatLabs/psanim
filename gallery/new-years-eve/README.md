# New Year's Eve

A countdown to midnight on the 31st of December. The ball comes down its
pole and lands on the first stroke; fireworks and confetti go up, Auld Lang
Syne plays, the new year swells up in silver balloons, and foil balloons rise
and settle into a greeting in seven languages.

It is one program and two things:

- **a film** of 56 seconds with sound (1280x720, 30 fps), from 23:59:45;
- **a live widget**, for a page or the Mac's desktop, that counts to the real
  midnight and then does the same.

[Watch it, and count down live, on the site](https://pscatlabs.github.io/psanim/new-year.html).

## The widget

In a page, with psanim's web files beside it: [the web
guide](../../docs/widgets-guide/web.md) lists them under "1. The files",
with the ones that `sound` needs:

```html
<psanim-widget src="new-years-eve.ps" time="run" sound scale="1" timeout="30000"
               params='{"Signal": "clock"}'
               aria-label="A countdown to the New Year"></psanim-widget>
```

A browser plays sound only after a click or a key on the page. `scale="1"`
draws 1280 by 720 pixels whatever the size of the box; without it a large
widget on a Retina screen draws four times as many, which is too much for 30
frames a second (below). `time="run"` is needed: without it the widget stops
making sounds after an hour.

On a Mac, with [the menu-bar app](../../docs/widgets-guide/mac.md):

```sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/new-years-eve.json
```

**Open it a minute or more before midnight.** It makes its balloons, one a
frame, when it opens; opened later than that, the ones not yet made appear as
they are ready.

| Parameter | |
|---|---|
| `Signal` | `clock` for the widget: the host's clock. Not given, it is the film |
| `Year` | the year that begins (default 2027). `0` counts to every midnight, without the year: a rehearsal |
| `Start` | the film only: the time of day it opens at (default `(23:59:45)`) |

**What it takes the date to be.** A host tells a movie the time of day and
the day of the week, not the date. The widget works out which weekday the 1st
of January of `Year` is (a Friday, for 2027) and counts to the next midnight
that begins one. So it is right in the six days before New Year and on the
day itself, and wrong at any other time: earlier in December it counts to an
earlier Friday. After midnight the greeting stays up for a day, still. Set
`Year` for the next one.

It draws 30 frames a second from 21 seconds before midnight until 41 seconds
after, once a second while it counts, and after an hour of the new year
once an hour.

**After hours out of sight** (a locked screen, a covered window, a hidden tab)
the engine first runs the 30 ticks a second it missed, then draws. That costs
about 1.6 µs a tick in the app and 2.4 in a page, on an Apple M-series laptop:

| Out of sight | The Mac app, which gives a picture 1 s | A page |
|---|---|---|
| 1 hour | back in 0.2 s | 0.3 s |
| 8 hours | back in about 4 s: cut short once, tried again after 2 s | 2 s |
| 60 hours | back in about 5 minutes, nearly all of it waiting between tries | 15 s |

While the Mac app waits to try again it shows a red exclamation mark.
`"timeout_ms": 5000` in the widget's config lets it do 60 hours in about 20
seconds. A page has no second try: a picture that takes longer than `timeout`
stops the widget until the page is loaded again, so the markup above allows 30
seconds (5 is the default, about 19 hours). When the picture is back it shows
the present moment, and the sounds go on from there; those it missed are not
played. The app's clock stops while the Mac sleeps (Apple's documentation; not
tried here), so only the hours it was awake count.

To see midnight now, move the clock with a file of signals, or run the film: in a
page, the same element without `Signal`, and with `time="hold"`. The site's page
does that, and it shows the countdown only from 26 December to 1 January.

## The greetings

| | | Checked against |
|---|---|---|
| Happy New Year! | English | |
| 새해 복 많이 받으세요 | Korean | [Duolingo](https://blog.duolingo.com/happy-new-year-translations), [Wiktionary](https://en.wiktionary.org/wiki/Happy_New_Year) |
| あけましておめでとうございます | Japanese, polite, said once the year has begun | [Wikipedia](https://en.wikipedia.org/wiki/Japanese_New_Year), [Wiktionary](https://en.wiktionary.org/wiki/%E3%81%82%E3%81%91%E3%81%BE%E3%81%97%E3%81%A6%E3%81%8A%E3%82%81%E3%81%A7%E3%81%A8%E3%81%86%E3%81%94%E3%81%96%E3%81%84%E3%81%BE%E3%81%99) |
| 新年快樂 | Chinese, traditional characters | [Cochrane Taiwan](https://taiwan.cochrane.org/news/lunar-new-year-greeting-cheer-you-cochrane-taiwan), [SBS Chinese](https://www.sbs.com.au/language/chinese/en/article/eight-lunar-new-year-greetings-you-need-to-know/uja83cxd6), Wiktionary |
| สวัสดีปีใหม่ | Thai | [Wikivoyage](https://en.wikivoyage.org/wiki/Thai_phrasebook), Wiktionary |
| ¡Feliz Año Nuevo! | Spanish | Duolingo, Wiktionary |
| Bonne année ! | French | Duolingo, Wiktionary |

They were compared with those pages letter by letter. No native reader has
looked at them yet.

## Techniques

- **One clock.** Everything is a function of the seconds since midnight. The
  film counts them from `Start`, the widget from the host's `weektime`, so
  a frame of one is a frame of the other.
- **One table of sounds.** The film's `/Cues` and the widget's `step` read
  the same `score`: the tune, its bass, the bell and each shell's thump.
- **Balloons from a font.** `ff-balloon` is a *font functor*: a font in, a
  font out, whose letters are inflated and shaded as foil. It is PostScript,
  from PSCat's `lib/fontkit.ps`. Five metals: gold, rose, silver, copper and
  chrome.
- **No font to install.** The letters are recorded in the program as paths, a
  path for each thing a reader calls a letter (a Thai consonant with its
  marks is one). `outlines.py` recorded them.
- **Made once.** A balloon takes about 70 ms to make and next to nothing to
  show again, so each is kept with `cachedlayer`, made while the clock
  counts, and moved by a `motion`. At rest a whole greeting is one picture.
- **One file.** A page and the Mac's app give a movie no other files to read,
  so the functor and the outlines are appendices of the program.

## How long a frame takes

At 1280 by 720, on an Apple M-series laptop with other work running:

| | `psanim bench`, one thread | The widget in headless Chromium |
|---|---|---|
| Counting | 7 ms | 9 ms (20 at most) |
| Midnight: shells, confetti, the year | 20 ms | 26 ms (33 at most; 65 once) |
| Balloons rising, the tune | 16 ms | 19 ms (76 at most) |
| Every balloon up, at rest | 8 ms | 9 ms (13 at most) |

A frame at 30 a second has 33 ms. The figures are medians, of balloons
already made (30 December 2026, with seven greetings; the browser's from three
runs). The browser column is the widget above at `scale="1"`, which drew 28 to 30
frames a second throughout. It made its 79 balloons in its first 8 seconds. Without `scale`, 1280 wide on a
Retina screen (2560 by 1440 pixels), an earlier version of it fell to 12 to 15
frames a second after midnight.

## Licences and credits

- **The tune** is the traditional melody of *Auld Lang Syne*, verse and
  chorus, in the public domain; its notes were checked against
  [the score at Wikipedia](https://en.wikipedia.org/wiki/Auld_Lang_Syne) and
  [a second one](https://pages.cpsc.ucalgary.ca/~bdstephe/217_F26/auld_lang_syne.txt).
  The bass was written for this film. The sounds are psanim's built-in
  voices; there is no recording in it.
- **The letters** are outlines from four faces under the
  [SIL Open Font License 1.1](OFL.txt): Fredoka (Latin and numerals,
  the Fredoka Project Authors), Jua (Korean, the Jua Project Authors), Zen
  Maru Gothic (Japanese and Chinese, the Zen Maru Gothic Project Authors) and Mali (Thai,
  the Mali Project Authors).
- **The balloon functor** is the first part of `lib/fontkit.ps` from
  [PSCat](https://github.com/PSCatLabs/pscat), commit `05b9c40e`, unchanged,
  under MIT or Apache-2.0.
- The rest is psanim's, under its licence.

## Render

```sh
psanim check  gallery/new-years-eve/new-years-eve.ps --all
psanim sheet  gallery/new-years-eve/new-years-eve.ps --at 5.2,14.8,15.4,18,30.5,55 -o eve.png
psanim render gallery/new-years-eve/new-years-eve.ps -o new-years-eve.mp4
```
