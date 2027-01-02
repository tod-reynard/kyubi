# Drawings from bots

How a bot shows a diagram inside its message, so that kyubi draws it and
every other client still shows something readable. The decisions behind
it are [D932 and D933](architecture.md#decision-records). What follows
was tested on 2026-12-26 with Mermaid 12.4.1 and kyubi's own drawing
process.

## The message

Send the SVG as an ordinary code block tagged `svg`. Nothing in it is
kyubi's own, so a client that does not draw shows the code. Never put
SVG markup itself into `formatted_body`: other clients drop it.

```json
{
  "msgtype": "m.text",
  "body": "How an order goes\n```mermaid\nflowchart TD\n  A[Order received] --> B{In stock?}\n```",
  "format": "org.matrix.custom.html",
  "formatted_body": "<p>How an order goes</p><pre><code class=\"language-svg\">&lt;svg xmlns=...&gt;...&lt;/svg&gt;</code></pre>"
}
```

- **Escape the SVG** as any text in HTML: `&`, `<` and `>`.
- **The text begins with `<svg`** or an XML declaration, with nothing
  before it.
- **`body` may say something else.** Kyubi does not compare the two. The
  diagram's own source, such as Mermaid's, is short and readable, and is
  what a client without formatting shows, and most notifications.
- **Words before the block** say what the drawing is for whoever cannot
  see it.

A person writes the same by hand: a fence tagged `svg` in the message
field.

## Limits

- **An event holds 65,536 bytes**
  ([Matrix specification, Size limits](https://spec.matrix.org/latest/client-server-api/#size-limits)),
  and encryption makes the content a third longer. So keep the content
  under about 48 kB in an encrypted room. Mermaid's diagrams with their
  numbers rounded took 7 to 26 kB in both themes.
- **Send a larger one as an image message** (`m.image`) with the type
  `image/svg+xml` and its width and height. Kyubi draws those up to 1
  MiB, and one sent as a file (`m.file`) too, on the file's card.
- **At most 600 by 400 pixels** are shown in the timeline. A drawing
  that is much taller shows its upper part, and a press opens all of it.
  A wide diagram (`flowchart LR`) is easier to read there than a tall
  one.
- **Eight drawings in a message** are drawn; further ones stay code.
- **Two seconds** is all a drawing gets, once.
- **Nothing is fetched**, no script runs and nothing moves. A picture
  has to be inside the file as a `data:` address.
- **The fonts are kyubi's**: a sans-serif and a monospaced one for
  Latin, Greek and Cyrillic. Other scripts become empty boxes, for now.
- **HTML inside the SVG** (`foreignObject`) is not drawn. Kyubi then
  says that some text may be missing.

## The reader's theme

Use the names CSS has for it, in attributes or a style sheet:

| Name | Is |
|---|---|
| `currentColor`, `CanvasText` | the text |
| `Canvas` | the ground |
| `GrayText`, `LinkText`, `Mark` | faint text, a link, a highlight |
| `AccentColor`, `AccentColorText` | the accent, and text on it |
| `ButtonFace`, `ButtonBorder` | the fill and the edge of a box |
| `light-dark(a, b)` | `a` in a light theme and `b` in a dark one |
| `@media (prefers-color-scheme: dark) { … }` | a style sheet's rules for a dark theme |

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 40">
  <rect width="160" height="40" rx="6" fill="ButtonFace" stroke="ButtonBorder"/>
  <text x="80" y="25" text-anchor="middle" fill="currentColor">Build passed</text>
</svg>
```

A drawing that uses none of them stands on white in a dark theme, as on
paper.

## Mermaid

Mermaid needs a browser, so the bot runs it, for example with
`mermaid-cli`. Its defaults lose the labels of several kinds of diagram,
because they are HTML. This configuration draws right:

```json
{"theme": "default", "look": "classic", "htmlLabels": false, "fontFamily": "sans-serif"}
```

```sh
mmdc -i order.mmd -o light.svg -c light.json -b transparent --no-font-embed
mmdc -i order.mmd -o dark.svg -c dark.json -b transparent --no-font-embed
```

`dark.json` is the same with `"theme": "dark"`. The two files differ in
their style sheets, so the dark one's rules can be added to the light
file:

```js
import { readFileSync, writeFileSync } from "node:fs";
const style = /<style>([^]*?)<\/style>/;
const [light, dark] = ["light.svg", "dark.svg"].map((f) => readFileSync(f, "utf8"));
const rules = dark.match(style)[1];
writeFileSync("order.svg", light.replace(style, (_, css) =>
  `<style>${css}@media (prefers-color-scheme: dark){${rules}}</style>`));
```

- **Both themes** come out right for flowcharts, sequence, class, state
  and Gantt diagrams.
- **Pie and entity relationship diagrams** keep some light fills outside
  their style sheet. Send the light file alone, which then stands on
  white.
- **To make it smaller**, round the numbers with `svgo` and only its
  plugins `convertPathData` and `cleanupNumericValues`
  (`floatPrecision: 1`). A flowchart went from 62 kB to 21 kB. Its
  plugins that rewrite styles lose colours.
