# The Quadratic Formula

ax² + bx + c = 0 solved for x, in 43 seconds (1280x720, 30 fps). Each line of the
derivation becomes the next on screen, and every term is a displayed formula: the
fractions, the brackets, the square root and the ± are laid out by PSCat's mathkit, and
slide, fade and cross-fade into place.

1. **The question.** `ax² + bx + c = 0` fades in, with "Solve for x" under it.
2. **Take c from both sides.** The `+ c` and the `0` fade out; `−c` arrives on the right.
3. **Divide both sides by a.** `ax²` becomes `x²`, `bx` becomes `(b/a)x` and `−c` becomes
   `−c/a`, each changing as it moves.
4. **Complete the square.** `b²/4a²` arrives on both sides.
5. **The left side is a square.** It fades into `(x + b/2a)²` while the right side holds.
6. **One denominator.** The right side becomes `(b² − 4ac)/4a²`.
7. **Square root.** The brackets fade, `x + b/2a` slides out of them, and `±` arrives.
8. **Take b/2a from both sides.** `− b/2a` arrives on both sides; on the left the two
   cancel and fade, and x closes the gap.
9. **The formula.** The two fractions on the right lift away and one fraction comes up
   in their place, glides to the centre and is framed.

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
  The terms share one options dictionary (`<< /MathHand false >>`, x written plainly),
  so untagged terms still pair by content: `x` and `+ b/2a` slide out of the brackets.
- **Moves that would overprint are staged.** Each move is its own `morphruns` call on two
  lines, so it can have its own `/Rise`. Where b/2a is taken from both sides, the new
  terms come up from well below. The two cancelling terms then fade where they stand,
  leaving a gap (a blank formula of `\\quad`s as wide as they were), and only then does x
  close it. In the last move the old right side lifts away before the single fraction
  comes up from below.
- **An aligned derivation.** Every line tags its equals sign `/eq` and `/Align /eq`
  holds it still; on the last move the sign glides, by a second `keyframes` track, to
  where the answer is centred.
- The answer is framed by a rounded box round the `runbox`es of the last line, drawn on with `trimpath`.

## Commands

```sh
psanim check  gallery/quadratic-formula/quadratic-formula.ps --all
psanim sheet  gallery/quadratic-formula/quadratic-formula.ps -o out/quadratic-formula/sheet.png
psanim frame  gallery/quadratic-formula/quadratic-formula.ps --at 41 -o out/quadratic-formula/poster.png
psanim render gallery/quadratic-formula/quadratic-formula.ps -o out/quadratic-formula/quadratic-formula.mp4
```
