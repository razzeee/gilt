# gilt design guide

Use **Royal decree** for the documentation site, diagrams, release graphics
and presentations. The purple gavel and gold lettering are the signature.
On a reference page, carry the colors into links and navigation and leave
the space around code examples quiet.

![A judge's purple gavel with a gold band beside the words "gilt is here"](assets/royal-decree.png)

## Color

The [reference artwork](assets/royal-decree.png) uses twelve solid colors
and a transparent background. These are the exact colors, ordered from
shadow to highlight within each material.

| Detail | Colors |
| --- | --- |
| Outline and deepest shadow | `#150E29` |
| Gavel and sound block | `#33194F`, `#462571`, `#61379E`, `#9861DB`, `#C99AFF` |
| Gold lettering and metal band | `#B8611F`, `#FFAA24`, `#FFDA4B`, `#FFF194` |
| Lettering highlights and "is here" | `#FFF9E1` |
| Small spark | `#FF6475` |

### Documentation themes

| Role | Light | Dark |
| --- | --- | --- |
| Page | `#FFFFFF` | `#150E29` |
| Code and example background | `#FFF9E1` | `#33194F` |
| Body text and headings | `#150E29` | `#FFF9E1` |
| Underlined links and focus rings | `#61379E` | `#C99AFF` |
| Current navigation item | `#462571` on `#FFF9E1` | `#FFDA4B` on `#33194F` |
| Primary action | `#FFF9E1` on `#61379E` | `#150E29` on `#FFDA4B` |

On light pages, use gold for small fills and illustrations. Gold text on
white has only 1.37:1 contrast. Use purple for emphasis instead. In dark
mode, reserve gold for the current location or the main action. Keep links
lavender so readers can tell them apart from highlighted text.

Check normal text at 4.5:1 or higher and large text, focus indicators and
meaningful graphics at 3:1 or higher. Check syntax colors against the code
background separately. Keep focus visible on filled controls with an offset
outline.

## Typography

| Role | Typeface | Weight and spacing |
| --- | --- | --- |
| Wordmark | Custom pixel lettering | Use the artwork at integer scales |
| Page titles and headings | Space Grotesk | 700 for titles, 600 for sections, 1.2 line height |
| Prose and navigation | Inter | 400 for text, 600 for emphasis, 1.6 line height for prose |
| Code, commands and diagnostics | JetBrains Mono | 400, 1.5 line height, ligatures off |

Use `system-ui, sans-serif` as the fallback for headings and prose.
Use `ui-monospace, monospace` for code. Keep operators such as `!=` and
`>=` visible as separate characters so readers can match the source.

The lowercase `g` curves back under its bowl. Leave six pixels between the
dot and stem of the `i` at native size. The `l` has a stepped foot and the
`t` has a short crossbar. Leave three pixels between letters in each word
of "is here". Keep these details when redrawing the mark in other colors.

## Writing and layout

- Spell `gilt` in lowercase. Use sentence case for headings and controls.
- Start guides with the task the reader can complete. Put a runnable example
  next to its expected result and say what the result establishes.
- Aim for 65 to 75 characters per line of prose and a line height near 1.6.
  Keep examples aligned with the text. Let long code blocks scroll inside
  their own bounds on narrow screens.
- Give a diagnostic a text label, the failing expression and an input that
  exposes it when available. Distinguish a failed proof from an incomplete
  proof or a passing example in words. Gold has no verification meaning.

## Illustrations and diagrams

Use the full "gilt is here" graphic on announcements and opening slides.
For a small illustration, use the gavel and sound block together. Keep the
dark outline, transparent edges and flat bands of color. Scale the 192 × 84
pixel original by whole numbers with nearest-neighbor sampling. If the
lettering would be too small to read, use the name as live text.

In diagrams, use purple for ordinary steps and gold for the step under
discussion. Label each state directly so the diagram still works in
grayscale. Include a text equivalent for any result conveyed by the image.
Use empty alt text for artwork that repeats an adjacent heading.
