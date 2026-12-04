# The Quadratic Formula

ax² + bx + c = 0 solved for x, in 34 seconds (1280x720, 30 fps). Each line of the
derivation becomes the next on screen, and every term is a displayed formula: the
fractions, the square root and the ± are laid out by PSCat's mathkit, and slide, grow
and cross-fade into place.

1. **The question.** `ax² + bx + c = 0` fades in, with "Solve for x" under it.
2. **Take c from both sides.** The `+ c` and the `0` fade out; `−c` arrives on the right.
3. **Divide both sides by a.** `ax²` becomes `x²`, `bx` becomes `(b/a)x` and `−c` becomes
   `−c/a`, each changing as it moves.
4. **Complete the square.** `b²/4a²` arrives on both sides.
5. **One square.** The left side becomes `(x + b/2a)²` and the right side one fraction,
   `(b² − 4ac)/4a²`.
6. **Square root, then take b/2a.** `x + b/2a = ±√(b² − 4ac)/2a`, then the formula itself,
   which glides to the centre and is ringed.

## Techniques

- **Formulas as terms.** Every term is `[/tex (TeX)]`, set by mathkit at the current
  font's size. The run-list words treat it like any other term: `morphruns` moves it,
  `runbox` gives its box, `runwidth` measures it.
- **Spacing.** Each term is laid out on its own, so a lone relation or operator is
  written `({}={})` or `({}+bx)`: TeX then spaces it as it would inside one formula.
- **Pairing.** A term that changes on the way is tagged, `[/as /b [/tex ({}+bx)]]` in one
  line and `[/as /b [/tex ({}+\\frac{b}{a}x)]]` in the next, and cross-fades as it moves.
  Where three terms become one (the left side becoming a square), none is tagged: they
  fade out together as the square fades in, rather than sliding through each other.
- **An aligned derivation.** Every line tags its equals sign `/eq` and `/Align /eq`
  holds it still; on the last move the sign glides, by a second `keyframes` track, to
  where the answer is centred.
- The answer is ringed with pkdiagram's `circled` round the `runbox`es of the last line.

## Commands

```sh
psanim check  gallery/quadratic-formula/quadratic-formula.ps --all
psanim sheet  gallery/quadratic-formula/quadratic-formula.ps -o out/quadratic-formula/sheet.png
psanim frame  gallery/quadratic-formula/quadratic-formula.ps --at 31 -o out/quadratic-formula/poster.png
psanim render gallery/quadratic-formula/quadratic-formula.ps -o out/quadratic-formula/quadratic-formula.mp4
```
