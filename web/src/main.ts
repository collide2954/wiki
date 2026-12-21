/**
 * The live editor of the edit page (D6, D22, D578). When the browser can
 * run it, it replaces the text box with a CodeMirror editor that shares
 * its text through a Loro document with the other editors (D4, D144). The
 * form works without it.
 *
 * This module only joins the others to the page. The unit tests cover the
 * modules that it uses; the browser tests in `e2e/live.spec.ts` cover it.
 */
import { defaultKeymap } from "@codemirror/commands";
import type { EditorState, TransactionSpec } from "@codemirror/state";
import { Annotation } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { LoroDoc, UndoManager } from "loro-crdt";
// The index of the web build does not declare its start function.
import init from "loro-crdt/web/loro_wasm.js";
import { applyChanges, deltaToChanges } from "./binding.ts";
import { prefixLines, wordCount, wrap } from "./format.ts";
import { decodePresence, encodePresence } from "./presence.ts";
import { markdown, sourceMode } from "./preview.ts";
import { type ClientMessage, decodeServer, encodeClient, type ServerMessage } from "./protocol.ts";
import type { Remote } from "./remote.ts";
import { preview, remotes, SOURCE_KEY, setRemotes, toggleSource } from "./view.ts";

/** Marks a transaction that came from another editor. */
const fromOthers = Annotation.define<boolean>();

/** The wait before a closed connection opens again. */
const RECONNECT_MS = 1000;

/** The wait before a moved selection goes to the others. */
const PRESENCE_MS = 50;

function element<T extends HTMLElement>(tag: string, attrs: Record<string, string>, text = ""): T {
  const e = document.createElement(tag) as T;
  for (const [k, v] of Object.entries(attrs)) {
    e.setAttribute(k, v);
  }
  e.textContent = text;
  return e;
}

async function start(form: HTMLFormElement): Promise<void> {
  const area = form.querySelector<HTMLTextAreaElement>("textarea[name=body]");
  const summary = form.querySelector<HTMLInputElement>("input[name=summary]");
  const live = form.dataset.live;
  const wasm = form.dataset.wasm;
  if (!area || !summary || !live || !wasm) {
    return;
  }
  await init({ module_or_path: wasm });
  const doc = new LoroDoc();
  const text = doc.getText("body");
  const undo = new UndoManager(doc, { mergeInterval: 500, maxUndoSteps: 200 });

  // The toolbar, the editor and the status line take the place of the box.
  const toolbar = element<HTMLDivElement>("div", {
    class: "editor-toolbar",
    role: "toolbar",
    "aria-label": "Format",
  });
  const host = element<HTMLDivElement>("div", { class: "editor-host" });
  const present = element<HTMLUListElement>("ul", {
    class: "present",
    "aria-label": "Editors present",
  });
  const status = element<HTMLParagraphElement>("p", {
    class: "editor-status",
    role: "status",
  });
  const words = element<HTMLSpanElement>("span", { class: "words" });
  const state = element<HTMLSpanElement>("span", { class: "connection" }, "Connecting");
  status.append(words, " · ", state);
  const label = form.querySelector<HTMLLabelElement>("label[for=body]");

  let view: EditorView | null = null;
  let socket: WebSocket | null = null;
  let editedOffline = false;
  let saving = false;
  const others = new Map<number, { name: string; body: Uint8Array }>();

  const send = (m: ClientMessage): boolean => {
    if (socket?.readyState !== WebSocket.OPEN) {
      return false;
    }
    socket.send(encodeClient(m));
    return true;
  };

  const showOthers = () => {
    const list: Remote[] = [];
    present.replaceChildren();
    for (const [peer, o] of others) {
      present.append(element("li", { class: `cm-remote-${peer % 4}` }, o.name));
      const sel = decodePresence(doc, o.body);
      if (sel) {
        list.push({ peer, name: o.name, ...sel });
      }
    }
    if (view) {
      const v = view;
      // A change from inside an update of the view waits for it to end.
      queueMicrotask(() => v.dispatch({ effects: setRemotes.of(list) }));
    }
  };

  let presenceTimer = 0;
  const sendPresence = () => {
    window.clearTimeout(presenceTimer);
    presenceTimer = window.setTimeout(() => {
      const sel = view?.state.selection.main;
      if (sel) {
        send({ kind: "presence", body: encodePresence(text, sel) });
      }
    }, PRESENCE_MS);
  };

  const run = (command: (s: EditorState) => TransactionSpec) => () => {
    if (view) {
      view.dispatch(command(view.state));
      view.focus();
    }
  };
  const source = element<HTMLButtonElement>(
    "button",
    { type: "button", "aria-pressed": "false", title: `Show the source (${SOURCE_KEY})` },
    "Source",
  );
  const buttons: [string, string, () => void][] = [
    ["Bold", "Bold", run((s) => wrap(s, "**", "**", "bold text"))],
    ["Italic", "Italic", run((s) => wrap(s, "*", "*", "italic text"))],
    ["Heading", "Heading", run((s) => prefixLines(s, "## "))],
    ["List", "List", run((s) => prefixLines(s, "- "))],
    ["Link", "Link to a page", run((s) => wrap(s, "[[", "]]", "Page title"))],
  ];
  for (const [name, title, act] of buttons) {
    const b = element<HTMLButtonElement>("button", { type: "button", title }, name);
    b.addEventListener("click", act);
    toolbar.append(b);
  }
  source.addEventListener("click", () => {
    if (view) {
      toggleSource(view);
      view.focus();
    }
  });
  toolbar.append(source);

  const makeView = () => {
    // The label moves from the hidden box to the editor.
    area.hidden = true;
    area.after(toolbar, present, host, status);
    if (label) {
      label.htmlFor = "";
      label.id = "body-label";
    }
    view = new EditorView({
      doc: text.toString(),
      parent: host,
      extensions: [
        markdown,
        preview(),
        remotes,
        EditorView.lineWrapping,
        EditorView.contentAttributes.of(
          label
            ? { "aria-labelledby": "body-label", "aria-multiline": "true" }
            : { "aria-label": "Text", "aria-multiline": "true" },
        ),
        // D181: each person undoes only their own changes.
        keymap.of([
          { key: "Mod-z", run: () => undo.undo() },
          { key: "Mod-y", run: () => undo.redo() },
          { key: "Mod-Shift-z", run: () => undo.redo() },
        ]),
        keymap.of(defaultKeymap),
        EditorView.updateListener.of((u) => {
          for (const tr of u.transactions) {
            if (tr.docChanged && !tr.annotation(fromOthers)) {
              applyChanges(text, tr.changes);
              doc.commit({ origin: "view" });
            }
          }
          if (u.docChanged) {
            words.textContent = `${wordCount(u.state.doc.toString())} words`;
          }
          if (u.selectionSet || u.docChanged) {
            sendPresence();
          }
          source.setAttribute("aria-pressed", String(u.state.field(sourceMode)));
        }),
      ],
    });
    words.textContent = `${wordCount(text.toString())} words`;
    // Text typed in the box before the editor started is not lost.
    if (area.value !== area.defaultValue) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: area.value } });
    }
  };

  // Changes from the others, and from undo, go to the view.
  doc.subscribe((batch) => {
    if (batch.origin === "view" || !view) {
      return;
    }
    for (const event of batch.events) {
      if (event.diff.type === "text") {
        view.dispatch({
          changes: deltaToChanges(event.diff.diff),
          annotations: fromOthers.of(true),
        });
      }
    }
    showOthers();
  });
  doc.subscribeLocalUpdates((update) => {
    if (!send({ kind: "update", update })) {
      editedOffline = true;
    }
  });

  const receive = (m: ServerMessage) => {
    switch (m.kind) {
      case "welcome":
        state.textContent = `Connected as ${m.name}`;
        break;
      case "update":
        doc.import(m.update);
        if (!view) {
          makeView();
        }
        if (editedOffline) {
          // D47: edits made with no connection go to the server now.
          editedOffline = false;
          send({ kind: "update", update: doc.export({ mode: "update" }) });
        }
        break;
      case "presence":
        others.set(m.peer, { name: m.name, body: m.body });
        showOthers();
        break;
      case "left":
        others.delete(m.peer);
        showOthers();
        break;
      case "saved":
        if (saving) {
          window.location.assign(form.action);
        } else {
          state.textContent = "Another editor saved the page";
        }
        break;
      case "refused":
        saving = false;
        state.textContent = m.reason;
        break;
    }
  };

  const connect = () => {
    const url = new URL(live, window.location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    const ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    ws.addEventListener("open", () => {
      socket = ws;
      send({ kind: "join", version: doc.oplogVersion().encode() });
    });
    ws.addEventListener("message", (e: MessageEvent<ArrayBuffer>) => {
      receive(decodeServer(new Uint8Array(e.data)));
    });
    ws.addEventListener("close", () => {
      socket = null;
      others.clear();
      showOthers();
      state.textContent = "Offline. Your changes stay here and go to the server later.";
      window.setTimeout(connect, RECONNECT_MS);
    });
  };

  form.addEventListener("submit", (e) => {
    if (view && send({ kind: "save", summary: summary.value })) {
      e.preventDefault();
      saving = true;
      state.textContent = "Saving";
    } else if (view) {
      area.value = view.state.doc.toString();
    }
  });
  connect();
}

const form = document.querySelector<HTMLFormElement>("form[data-live]");
if (form) {
  void start(form);
}
