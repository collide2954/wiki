/**
 * The parts of the editor that need a browser: the plugin of the preview,
 * its key, and the drawing of the other editors. The unit tests cover the
 * logic that these use; the browser tests in `e2e/live.spec.ts` cover
 * this module.
 */
import { type Extension, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  keymap,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { previewDecorations, setSource, sourceMode } from "./preview.ts";
import { type Remote, remoteRanges } from "./remote.ts";

/** Switches between the preview and the raw source. */
export function toggleSource(view: EditorView): boolean {
  view.dispatch({ effects: setSource.of(!view.state.field(sourceMode)) });
  return true;
}

/** The key that switches to the raw source and back (D22). */
export const SOURCE_KEY = "Mod-Alt-s";

/** The preview, its source switch and its key. */
export function preview(): Extension {
  return [
    sourceMode,
    ViewPlugin.fromClass(
      class {
        decorations: DecorationSet;
        constructor(view: EditorView) {
          this.decorations = previewDecorations(view.state);
        }
        update(u: ViewUpdate) {
          const switched = u.transactions.some((tr) => tr.effects.some((e) => e.is(setSource)));
          if (u.docChanged || u.selectionSet || switched) {
            this.decorations = previewDecorations(u.state);
          }
        }
      },
      { decorations: (p) => p.decorations },
    ),
    keymap.of([{ key: SOURCE_KEY, run: toggleSource }]),
  ];
}

class Caret extends WidgetType {
  constructor(
    readonly name: string,
    readonly color: number,
  ) {
    super();
  }

  override eq(other: Caret): boolean {
    return other.name === this.name && other.color === this.color;
  }

  toDOM(): HTMLElement {
    const caret = document.createElement("span");
    caret.className = `cm-remote-caret cm-remote-${this.color}`;
    caret.setAttribute("aria-hidden", "true");
    // The stylesheet shows the name, so it is not part of the text.
    caret.dataset.name = this.name;
    return caret;
  }
}

/** Sets the selections of the other editors. */
export const setRemotes = StateEffect.define<readonly Remote[]>();

/** The field that draws the selections of the other editors. */
export const remotes = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(setRemotes)) {
        return Decoration.set(
          remoteRanges(tr.state, e.value).flatMap((r) => {
            const caret = Decoration.widget({
              widget: new Caret(r.name, r.color),
              side: 1,
            }).range(r.head);
            const cls = `cm-remote-selection cm-remote-${r.color}`;
            return r.to > r.from
              ? [Decoration.mark({ class: cls }).range(r.from, r.to), caret]
              : [caret];
          }),
          true,
        );
      }
    }
    return value.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});
