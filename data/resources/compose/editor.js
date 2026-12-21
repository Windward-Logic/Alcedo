var editor = document.getElementById("editor");

var BLOCK_TAGS = { P: 1, DIV: 1, LI: 1, H1: 1, H2: 1, H3: 1, TD: 1, TH: 1 };
var MARKERS = {
  "────────────────────────": 1,
  "---------- Forwarded message ---------": 1,
};

function blockForNode(node) {
  var el = node && node.nodeType === 1 ? node : node && node.parentElement;
  while (el && el !== editor) {
    if (BLOCK_TAGS[el.tagName]) {
      return el;
    }
    el = el.parentElement;
  }
  return null;
}

function isMarker(block) {
  if (!block || block.tagName !== "P") {
    return false;
  }
  var text = (block.textContent || "").replace(/\u00a0/g, " ").trim();
  return Object.prototype.hasOwnProperty.call(MARKERS, text);
}

function escapeHtmlText(text) {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

// Written inline so the sent fragment keeps the same leading. Recipient
// clients drop the editor stylesheet.
var DEFAULT_LINE_HEIGHT = "1.5";

function stampDefaultLineHeight(block) {
  if (!block || isMarker(block) || block.closest("blockquote") || block.closest(".alcedo-signature")) {
    return;
  }
  if (block.style.lineHeight) {
    return;
  }
  block.style.margin = "0";
  block.style.lineHeight = DEFAULT_LINE_HEIGHT;
}

// The spacing menu lives outside the web view. Opening it blurs the
// editor and WebKit collapses the selection before the command runs.
var savedRange = null;
var editorSelecting = false;

function inEditor(node) {
  return !!node && (node === editor || editor.contains(node));
}

function rememberSelection() {
  var sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !inEditor(sel.anchorNode)) {
    return;
  }
  var range = sel.getRangeAt(0);
  if (range.collapsed && savedRange && !savedRange.collapsed && !editorSelecting) {
    return;
  }
  if (!inEditor(range.startContainer)) {
    return;
  }
  savedRange = range.cloneRange();
}

function restoreRange(range) {
  if (!range) {
    return;
  }
  var sel = window.getSelection();
  if (!sel) {
    return;
  }
  try {
    sel.removeAllRanges();
    sel.addRange(range);
  } catch (e) {}
}

function rangeForSpacing() {
  var live = null;
  var sel = window.getSelection();
  if (sel && sel.rangeCount > 0 && inEditor(sel.anchorNode)) {
    live = sel.getRangeAt(0);
  }
  var saved =
    savedRange && savedRange.startContainer && inEditor(savedRange.startContainer)
      ? savedRange
      : null;
  if (saved && (!live || (live.collapsed && !saved.collapsed))) {
    return saved;
  }
  return live;
}

function blocksForRange(range) {
  if (!range || !inEditor(range.startContainer)) {
    return [];
  }
  var found = [];
  function add(block) {
    if (block && found.indexOf(block) === -1) {
      found.push(block);
    }
  }
  add(blockForNode(range.startContainer));
  if (!range.collapsed) {
    add(blockForNode(range.endContainer));
    var walker = document.createTreeWalker(editor, NodeFilter.SHOW_ELEMENT, null);
    var node;
    while ((node = walker.nextNode())) {
      if (!BLOCK_TAGS[node.tagName]) {
        continue;
      }
      try {
        if (range.intersectsNode(node)) {
          add(node);
        }
      } catch (e) {}
    }
  }
  return found.filter(function (block) {
    return !found.some(function (other) {
      return other !== block && block.contains(other);
    });
  });
}

// How the page talks to its host. The GNOME app's web view registers the
// `compose` message handler. The desktop app shows the page in a frame and
// uses postMessage, to and from its parent at one exact origin only. That
// origin is written into the page by the desktop app (meta
// `alcedo-host-origin`); the frame never takes it from a message.
function gnomeHost() {
  return (
    window.webkit &&
    window.webkit.messageHandlers &&
    window.webkit.messageHandlers.compose
  );
}

function frameHostOrigin() {
  if (window.parent === window) {
    return null;
  }
  var meta = document.querySelector('meta[name="alcedo-host-origin"]');
  var origin = meta && meta.getAttribute("content");
  return origin ? origin : null;
}

var FRAME_HOST_ORIGIN = gnomeHost() ? null : frameHostOrigin();

function sendToHost(message) {
  var gnome = gnomeHost();
  if (gnome) {
    gnome.postMessage(JSON.stringify(message));
    return;
  }
  if (FRAME_HOST_ORIGIN !== null) {
    window.parent.postMessage(message, FRAME_HOST_ORIGIN);
  }
}

// `html` lets a caller that already serialized the body avoid doing it twice.
function postHtml(html) {
  sendToHost({
    type: "html",
    html: html === undefined ? editor.innerHTML : html,
  });
}

// Undo history. WebKit's own undo stack points at DOM nodes, and this
// script replaces nodes directly (setHtml, line spacing, image resize),
// which breaks that stack. So the page keeps full-body snapshots and
// handles undo and redo itself. WebKit's own history* inputs are cancelled.
// The state is not named `history`: that is window.history.
var HISTORY_MAX_STEPS = 200;
var HISTORY_MAX_BYTES = 8 * 1024 * 1024; // undo + redo together
var TYPING_COALESCE_MS = 1000;
var undoHistory = {
  undo: [],
  redo: [],
  current: null,
  bytes: 0,
  lastGroup: null,
  lastTime: 0,
};
var historyMuted = false; // true while alcedoCompose runs a command

function historyNow() {
  return Date.now();
}

function entrySize(entry) {
  return entry.html.length * 2;
}

function nodePath(node) {
  var path = [];
  while (node && node !== editor) {
    var parent = node.parentNode;
    if (!parent) {
      return null;
    }
    path.unshift(Array.prototype.indexOf.call(parent.childNodes, node));
    node = parent;
  }
  return node === editor ? path : null;
}

function serializePoint(node, offset) {
  var path = nodePath(node);
  return path ? [path, offset] : null;
}

function serializeSelection() {
  var sel = window.getSelection();
  if (!sel || sel.rangeCount === 0) {
    return null;
  }
  var range = sel.getRangeAt(0);
  if (!inEditor(range.startContainer) || !inEditor(range.endContainer)) {
    return null;
  }
  var start = serializePoint(range.startContainer, range.startOffset);
  var end = serializePoint(range.endContainer, range.endOffset);
  return start && end ? { start: start, end: end } : null;
}

function resolvePoint(point) {
  var node = editor;
  for (var i = 0; i < point[0].length; i += 1) {
    node = node.childNodes[point[0][i]];
    if (!node) {
      return null;
    }
  }
  var max = node.nodeType === 3 ? node.length : node.childNodes.length;
  return { node: node, offset: Math.min(point[1], max) };
}

// A path that no longer exists puts the caret at the end of the body.
function restoreSelection(saved) {
  var sel = window.getSelection();
  if (!sel) {
    return;
  }
  var range = document.createRange();
  var start = saved ? resolvePoint(saved.start) : null;
  var end = saved ? resolvePoint(saved.end) : null;
  try {
    if (start && end) {
      range.setStart(start.node, start.offset);
      range.setEnd(end.node, end.offset);
    } else {
      range.selectNodeContents(editor);
      range.collapse(false);
    }
    sel.removeAllRanges();
    sel.addRange(range);
  } catch (e) {}
}

function captureState(html) {
  return { html: html, sel: serializeSelection() };
}

// current.sel must hold the caret from just before the next change.
function refreshCurrentCaret() {
  var sel = serializeSelection();
  if (undoHistory.current && sel) {
    undoHistory.current.sel = sel;
  }
}

function historyReset(html) {
  undoHistory.undo = [];
  undoHistory.redo = [];
  undoHistory.bytes = 0;
  undoHistory.lastGroup = null;
  undoHistory.lastTime = 0;
  undoHistory.current = captureState(html === undefined ? editor.innerHTML : html);
}

function trimHistory() {
  var h = undoHistory;
  while (
    h.undo.length > 1 &&
    (h.undo.length > HISTORY_MAX_STEPS || h.bytes > HISTORY_MAX_BYTES)
  ) {
    h.bytes -= entrySize(h.undo.shift());
  }
}

// group is "insert", "delete" or "command". Typing bursts of the same
// group share one step. Returns the body HTML it serialized.
function commitChange(group) {
  var h = undoHistory;
  var next = captureState(editor.innerHTML);
  if (next.html === h.current.html) {
    if (next.sel) {
      h.current.sel = next.sel;
    }
    return next.html;
  }
  var now = historyNow();
  var joinsBurst =
    group !== "command" &&
    group === h.lastGroup &&
    now - h.lastTime < TYPING_COALESCE_MS;
  if (!joinsBurst) {
    h.undo.push(h.current);
    h.bytes += entrySize(h.current);
  }
  h.current = next;
  h.redo.forEach(function (entry) {
    h.bytes -= entrySize(entry);
  });
  h.redo = [];
  h.lastGroup = group;
  h.lastTime = now;
  trimHistory();
  return next.html;
}

function historyGroupFor(inputType) {
  switch (inputType) {
    case "insertText":
    case "insertCompositionText":
    case "insertFromComposition":
    case "deleteCompositionText":
      return "insert";
    case "deleteContentBackward":
    case "deleteContentForward":
    case "deleteWordBackward":
    case "deleteWordForward":
      return "delete";
    default:
      return "command";
  }
}

// One undo step per toolbar action: execCommand fires input events of
// its own, so they are muted while fn runs.
function runAsCommand(fn) {
  refreshCurrentCaret();
  historyMuted = true;
  try {
    fn();
  } finally {
    historyMuted = false;
  }
  postHtml(commitChange("command"));
}

function applyState(state) {
  endImgResize(false);
  editor.innerHTML = state.html;
  savedRange = null;
  hideImgOverlay();
  restoreSelection(state.sel);
  editor.focus({ preventScroll: true });
  var sel = window.getSelection();
  var node = sel && sel.rangeCount > 0 ? sel.focusNode : null;
  var el = node && node.nodeType === 1 ? node : node && node.parentElement;
  if (el && el.scrollIntoView) {
    el.scrollIntoView({ block: "nearest" });
  }
  undoHistory.lastGroup = null;
  postHtml(state.html);
}

function historyUndo() {
  var h = undoHistory;
  if (h.undo.length === 0) {
    return false;
  }
  refreshCurrentCaret();
  var previous = h.undo.pop();
  h.redo.push(h.current);
  h.bytes += entrySize(h.current) - entrySize(previous);
  h.current = previous;
  applyState(previous);
  return true;
}

function historyRedo() {
  var h = undoHistory;
  if (h.redo.length === 0) {
    return false;
  }
  refreshCurrentCaret();
  var next = h.redo.pop();
  h.undo.push(h.current);
  h.bytes += entrySize(h.current) - entrySize(next);
  h.current = next;
  applyState(next);
  return true;
}

function scrollEditorToTop() {
  window.scrollTo(0, 0);
  document.documentElement.scrollTop = 0;
  document.body.scrollTop = 0;
}

function placeCaretAtStart() {
  var sel = window.getSelection();
  if (!sel) {
    return;
  }
  var range = document.createRange();
  range.selectNodeContents(editor);
  range.collapse(true);
  sel.removeAllRanges();
  sel.addRange(range);
}

// focus() scrolls the caret into view. On the first map the view has no
// real height yet, so that scroll lands a line or two down and stays there.
function focusAtStart() {
  editor.focus({ preventScroll: true });
  placeCaretAtStart();
  scrollEditorToTop();
  var frames = 0;
  function settle() {
    scrollEditorToTop();
    frames += 1;
    if (frames < 8) {
      requestAnimationFrame(settle);
    }
  }
  requestAnimationFrame(settle);
}

var MIN_IMG_WIDTH = 32;
var imgOverlay = document.getElementById("alcedo-img-resize");
var activeImg = null;
var resizeState = null;

function isResizableImg(img) {
  if (!img || img.tagName !== "IMG") {
    return false;
  }
  if (!editor.contains(img)) {
    return false;
  }
  var src = img.getAttribute("src") || "";
  // The GNOME host shows a held picture as alcedo-cid://<sha256>; the desktop
  // app's page gives it as <mail origin>/cid/<sha256>.
  if (!/^alcedo-cid:\/\/|^[a-z-]+:\/\/[^/]+\/cid\/[0-9a-f]{64}$/.test(src)) {
    return false;
  }
  if (!img.hasAttribute("data-cid")) {
    return false;
  }
  if (img.naturalWidth <= 0) {
    return false;
  }
  if (img.closest("blockquote")) {
    return false;
  }
  if (img.closest(".alcedo-signature")) {
    return false;
  }
  return true;
}

function selectedResizableImg() {
  if (document.activeElement !== editor) {
    return null;
  }
  var sel = window.getSelection();
  if (!sel || sel.rangeCount !== 1) {
    return null;
  }
  var r = sel.getRangeAt(0);
  if (
    r.collapsed ||
    r.startContainer !== r.endContainer ||
    r.endOffset !== r.startOffset + 1
  ) {
    return null;
  }
  var node = r.startContainer.childNodes[r.startOffset];
  if (isResizableImg(node)) {
    return node;
  }
  return null;
}

function hideImgOverlay() {
  imgOverlay.classList.remove("visible");
  activeImg = null;
}

function positionImgOverlay() {
  if (!activeImg || !editor.contains(activeImg)) {
    hideImgOverlay();
    return;
  }
  var rect = activeImg.getBoundingClientRect();
  imgOverlay.style.left = rect.left + "px";
  imgOverlay.style.top = rect.top + "px";
  imgOverlay.style.width = rect.width + "px";
  imgOverlay.style.height = rect.height + "px";
  imgOverlay.classList.add("visible");
}

function updateImgOverlay() {
  if (resizeState) {
    return;
  }
  activeImg = selectedResizableImg();
  positionImgOverlay();
}

function selectImgNode(img) {
  var range = document.createRange();
  range.selectNode(img);
  var sel = window.getSelection();
  if (!sel) {
    return;
  }
  try {
    sel.removeAllRanges();
    sel.addRange(range);
  } catch (e) {}
}

function imgMaxWidth(img) {
  return Math.min(img.naturalWidth, Math.floor(editor.clientWidth));
}

function stripInlineSize(img) {
  img.style.removeProperty("width");
  img.style.removeProperty("height");
}

function applyImgSize(img, w) {
  img.setAttribute("width", String(w));
  img.setAttribute(
    "height",
    String(Math.round((w * img.naturalHeight) / img.naturalWidth))
  );
}

function restoreImgOrig(img, orig) {
  if (orig.width !== null) {
    img.setAttribute("width", orig.width);
  } else {
    img.removeAttribute("width");
  }
  if (orig.height !== null) {
    img.setAttribute("height", orig.height);
  } else {
    img.removeAttribute("height");
  }
  if (orig.style !== null) {
    img.setAttribute("style", orig.style);
  } else {
    img.removeAttribute("style");
  }
}

function beginImgResize(event, corner) {
  if (event.button !== 0 || !activeImg) {
    return;
  }
  // Clicking the image fires no beforeinput, so the caret is saved here.
  refreshCurrentCaret();
  var img = activeImg;
  var orig = {
    width: img.getAttribute("width"),
    height: img.getAttribute("height"),
    style: img.getAttribute("style"),
  };
  var startW = img.getBoundingClientRect().width;
  var maxW = imgMaxWidth(img);
  var minW = Math.min(MIN_IMG_WIDTH, maxW);
  stripInlineSize(img);
  img.style.maxWidth = "100%";
  img.style.height = "auto";
  event.target.setPointerCapture(event.pointerId);
  resizeState = {
    img: img,
    corner: corner,
    startX: event.clientX,
    startW: startW,
    maxW: maxW,
    minW: minW,
    pointerId: event.pointerId,
    captureEl: event.target,
    orig: orig,
  };
}

function moveImgResize(event) {
  if (!resizeState) {
    return;
  }
  var dx = event.clientX - resizeState.startX;
  var raw;
  if (resizeState.corner === "ne" || resizeState.corner === "se") {
    raw = resizeState.startW + dx;
  } else {
    raw = resizeState.startW - dx;
  }
  var w = Math.round(
    Math.max(resizeState.minW, Math.min(resizeState.maxW, raw))
  );
  applyImgSize(resizeState.img, w);
  positionImgOverlay();
}

function endImgResize(commit) {
  if (!resizeState) {
    return;
  }
  var state = resizeState;
  resizeState = null;
  try {
    state.captureEl.releasePointerCapture(state.pointerId);
  } catch (e) {}
  var img = state.img;
  var finalW = img.getAttribute("width");
  var origW = state.orig.width;
  var widthChanged = false;
  if (commit) {
    if (finalW === null || origW === null) {
      widthChanged = finalW !== origW;
    } else {
      var finalNum = parseInt(finalW, 10);
      var origNum = parseInt(origW, 10);
      widthChanged =
        isNaN(finalNum) || isNaN(origNum) || finalNum !== origNum;
    }
  }
  if (widthChanged) {
    postHtml(commitChange("command"));
  } else {
    restoreImgOrig(img, state.orig);
  }
  activeImg = img;
  positionImgOverlay();
}

function resetImgSize(img) {
  var had =
    img.hasAttribute("width") ||
    img.hasAttribute("height") ||
    img.style.width !== "" ||
    img.style.height !== "" ||
    img.style.maxWidth !== "";
  if (!had) {
    return;
  }
  selectImgNode(img);
  refreshCurrentCaret();
  img.removeAttribute("width");
  img.removeAttribute("height");
  img.style.removeProperty("width");
  img.style.removeProperty("height");
  img.style.removeProperty("max-width");
  if (img.style.length === 0) {
    img.removeAttribute("style");
  }
  updateImgOverlay();
  postHtml(commitChange("command"));
}

// The editor's text size in pixels, within the range of the setting.
var MIN_FONT_PX = 10;
var MAX_FONT_PX = 24;

// The letters of the desktop page's composer tools, which it runs with
// Ctrl+Shift+letter (`setToolKeys`). Empty unless an extension adds a tool.
var toolLetters = "";

window.alcedoCompose = {
  // The page's composer tools take Ctrl+Shift with these letters ("" for
  // none): a press is handed to the page instead of the editor.
  setToolKeys: function (letters) {
    toolLetters = typeof letters === "string" ? letters.toLowerCase() : "";
  },
  setTheme: function (dark) {
    document.body.classList.toggle("dark", dark === true);
  },
  // Whether the browser underlines misspelled words (GNOME's
  // spell-check-inline); WebKitGTK also needs its context told to check.
  setSpellCheck: function (on) {
    editor.setAttribute("spellcheck", on === false ? "false" : "true");
  },
  setFontSize: function (px) {
    if (typeof px !== "number" || !isFinite(px)) {
      return;
    }
    var clamped = Math.min(MAX_FONT_PX, Math.max(MIN_FONT_PX, Math.round(px)));
    document.body.style.fontSize = clamped + "px";
  },
  exec: function (cmd, value) {
    runAsCommand(function () {
      document.execCommand(cmd, false, value || null);
      editor.focus();
    });
  },
  insertHTML: function (html) {
    // Without a caret the command does nothing: a picture dropped on a body
    // nobody has clicked in yet would be lost.
    var sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || !inEditor(sel.anchorNode)) {
      editor.focus({ preventScroll: true });
      placeCaretAtStart();
    }
    runAsCommand(function () {
      document.execCommand("insertHTML", false, html);
      editor.focus();
    });
  },
  wrapTag: function (tag) {
    runAsCommand(function () {
      // The selection is text: written into HTML as it is, "Vec<u8>" or a
      // quoted "<img onerror=...>" would become markup.
      var text = escapeHtmlText(String(window.getSelection()));
      document.execCommand(
        "insertHTML",
        false,
        "<" + tag + ">" + text + "</" + tag + ">"
      );
      editor.focus();
    });
  },
  applyLineSpacing: function (mult) {
    if (mult !== "1" && mult !== "1.15" && mult !== "1.5" && mult !== "2") {
      return;
    }
    // Restored before runAsCommand saves the caret, so undo brings back
    // the selection the menu acted on, not the one the blur collapsed.
    var range = rangeForSpacing();
    editor.focus();
    if (range) {
      restoreRange(range);
    }
    runAsCommand(function () {
      var blocks = blocksForRange(range);
      if (blocks.length === 0) {
        document.execCommand("formatBlock", false, "div");
        var sel = window.getSelection();
        if (sel && sel.rangeCount > 0) {
          blocks = blocksForRange(sel.getRangeAt(0));
        }
      }
      blocks.forEach(function (block) {
        if (isMarker(block)) {
          return;
        }
        block.style.margin = "0";
        block.style.lineHeight = mult;
      });
      editorSelecting = true;
      rememberSelection();
      editorSelecting = false;
    });
  },
  getHtml: function () {
    return editor.innerHTML;
  },
  setHtml: function (html, focusStart) {
    endImgResize(false);
    savedRange = null;
    hideImgOverlay();
    editor.innerHTML = html || "";
    var loaded = editor.innerHTML;
    historyReset(loaded);
    postHtml(loaded);
    scrollEditorToTop();
    if (focusStart) {
      focusAtStart();
    }
  },
  placeCaretAt: function (x, y) {
    editor.focus();
    var range = document.caretRangeFromPoint ? document.caretRangeFromPoint(x, y) : null;
    if (range && inEditor(range.startContainer)) {
      restoreRange(range);
      savedRange = range.cloneRange();
    }
  },
  focus: function () {
    editor.focus();
  },
  focusStart: function () {
    focusAtStart();
  },
  scrollToStart: function () {
    scrollEditorToTop();
  },
  undo: historyUndo,
  redo: historyRedo,
  historyDepth: function () {
    return { undo: undoHistory.undo.length, redo: undoHistory.redo.length };
  },
};

editor.addEventListener("mousedown", function () {
  editorSelecting = true;
});
editor.addEventListener("mouseup", function () {
  rememberSelection();
  editorSelecting = false;
});
editor.addEventListener("keydown", function () {
  editorSelecting = true;
});
editor.addEventListener("keyup", function () {
  rememberSelection();
  editorSelecting = false;
});
editor.addEventListener("blur", function () {
  rememberSelection();
});
document.addEventListener("selectionchange", function () {
  if (document.activeElement === editor || editorSelecting) {
    rememberSelection();
  }
});

editor.addEventListener("input", function (event) {
  var sel = window.getSelection();
  if (sel && sel.rangeCount > 0) {
    stampDefaultLineHeight(blockForNode(sel.getRangeAt(0).startContainer));
  }
  // Commands commit once when they finish; a composition commits when
  // it ends. Committing after the stamp keeps the stamped style in the
  // same step.
  if (historyMuted || event.isComposing) {
    postHtml();
    return;
  }
  postHtml(commitChange(historyGroupFor(event.inputType)));
});
editor.addEventListener("compositionstart", refreshCurrentCaret);
editor.addEventListener("compositionend", function () {
  if (!historyMuted) {
    postHtml(commitChange("insert"));
  }
});
editor.addEventListener("beforeinput", function (event) {
  if (event.inputType === "historyUndo") {
    event.preventDefault();
    historyUndo();
  } else if (event.inputType === "historyRedo") {
    event.preventDefault();
    historyRedo();
  } else if (!historyMuted && !event.isComposing) {
    refreshCurrentCaret();
  }
});
// A pasted file is never inserted by the browser. The desktop app's page gets
// the pictures among them (the files themselves, which the page checks and
// sends to Rust); the GNOME host ignores pasted files, as it always has.
editor.addEventListener("paste", function (event) {
  var files = event.clipboardData ? event.clipboardData.files : null;
  if (!files || files.length === 0) {
    return;
  }
  event.preventDefault();
  if (FRAME_HOST_ORIGIN === null) {
    return;
  }
  for (var i = 0; i < files.length; i += 1) {
    if (files[i].type.indexOf("image/") === 0) {
      window.parent.postMessage(
        { type: "image", image: files[i] },
        FRAME_HOST_ORIGIN,
      );
    }
  }
});

var imgHandles = imgOverlay.querySelectorAll(".alcedo-img-handle");
imgHandles.forEach(function (handle) {
  handle.addEventListener("pointerdown", function (event) {
    event.preventDefault();
    beginImgResize(event, handle.getAttribute("data-corner"));
  });
  handle.addEventListener("pointermove", function (event) {
    if (resizeState) {
      moveImgResize(event);
    }
  });
  handle.addEventListener("pointerup", function () {
    endImgResize(true);
  });
  handle.addEventListener("pointercancel", function () {
    endImgResize(false);
  });
  handle.addEventListener("mousedown", function (event) {
    event.preventDefault();
  });
});

// `key` first, so Ctrl+Z follows the printed Z on Latin layouts such as
// QWERTZ. A non-Latin layout (Cyrillic, Greek) gives no Latin `key`, so
// the physical key decides there.
function historyLetter(event) {
  var key = (event.key || "").toLowerCase();
  if (/^[a-z]$/.test(key)) {
    return key;
  }
  var code = /^Key([A-Z])$/.exec(event.code || "");
  return code ? code[1].toLowerCase() : "";
}

function historyKeyAction(event) {
  if (!event.ctrlKey || event.altKey || event.metaKey || event.isComposing) {
    return null;
  }
  var key = historyLetter(event);
  if (key === "z") {
    return event.shiftKey ? "redo" : "undo";
  }
  return key === "y" && !event.shiftKey ? "redo" : null;
}

document.addEventListener(
  "keydown",
  function (event) {
    if (resizeState && event.key === "Escape") {
      event.preventDefault();
      endImgResize(false);
      return;
    }
    var action = historyKeyAction(event);
    if (action && inEditor(event.target)) {
      event.preventDefault();
      event.stopPropagation();
      endImgResize(false);
      if (action === "undo") {
        historyUndo();
      } else {
        historyRedo();
      }
    }
  },
  true
);

editor.addEventListener("click", function (event) {
  if (isResizableImg(event.target)) {
    selectImgNode(event.target);
    updateImgOverlay();
  }
});

editor.addEventListener("dblclick", function (event) {
  if (isResizableImg(event.target)) {
    event.preventDefault();
    resetImgSize(event.target);
  }
});

// Files dropped from the desktop are handled by the app, which shows
// images inline; WebKit's default would insert the file path as text.
// WebKitGTK names a dragged file only by its address ("text/uri-list"), and
// there the app takes every drop of one. Elsewhere that type alone is a link,
// which the editor itself takes.
var IS_LINUX = navigator.userAgent.indexOf("Linux") >= 0;
function dragHasFiles(event) {
  var types = event.dataTransfer ? Array.prototype.slice.call(event.dataTransfer.types) : [];
  return types.indexOf("Files") >= 0 || (IS_LINUX && types.indexOf("text/uri-list") >= 0);
}
// "dragenter" too: it is the only event for the first movement over each
// element, and a drag let go while the last answer was no is cancelled.
["dragenter", "dragover", "drop"].forEach(function (name) {
  document.addEventListener(name, function (event) {
    if (dragHasFiles(event)) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
    }
  });
});

editor.addEventListener("dragstart", function (event) {
  if (event.target && event.target.tagName === "IMG") {
    event.preventDefault();
  }
});

document.addEventListener("selectionchange", function () {
  updateImgOverlay();
});

editor.addEventListener("input", function () {
  updateImgOverlay();
});

editor.addEventListener("focus", function () {
  updateImgOverlay();
});

editor.addEventListener("blur", function () {
  if (!resizeState) {
    hideImgOverlay();
  }
});

window.addEventListener(
  "scroll",
  function () {
    positionImgOverlay();
  },
  { passive: true }
);
window.addEventListener("resize", function () {
  positionImgOverlay();
});

// The calls the desktop host may make, the same ones the GNOME app runs as
// scripts. Anything else in a message is ignored.
var HOST_CALLS = {
  exec: 1,
  insertHTML: 1,
  wrapTag: 1,
  applyLineSpacing: 1,
  getHtml: 1,
  setHtml: 1,
  placeCaretAt: 1,
  focus: 1,
  scrollToStart: 1,
  setTheme: 1,
  setFontSize: 1,
  setSpellCheck: 1,
  setToolKeys: 1,
};

function isHostArgument(value) {
  var kind = typeof value;
  return value === null || kind === "string" || kind === "number" || kind === "boolean";
}

function runHostCall(data) {
  if (!data || data.type !== "call" || typeof data.id !== "number") {
    return;
  }
  if (!Object.prototype.hasOwnProperty.call(HOST_CALLS, data.name)) {
    return;
  }
  var args = Array.isArray(data.args) ? data.args : [];
  if (!args.every(isHostArgument)) {
    return;
  }
  var value = window.alcedoCompose[data.name].apply(window.alcedoCompose, args);
  sendToHost({
    type: "result",
    id: data.id,
    value: value === undefined ? null : value,
  });
}

// Keys the desktop page acts on while the keyboard is in this frame, where
// the page's own key handlers never see them: Escape (discard), Ctrl+Enter
// (send), Ctrl+K (the link dialog) and Ctrl+Shift+H (the HTML source). Only
// these names are ever sent, and "tool" with a letter the page gave
// (`toolLetterFor`). The GNOME app catches the same keys in GTK, so this is the desktop's
// alone.
function hostKeyFor(event) {
  if (event.isComposing || event.altKey || event.metaKey) {
    return null;
  }
  if (event.key === "Escape") {
    return event.ctrlKey || event.shiftKey ? null : "escape";
  }
  if (!event.ctrlKey) {
    return null;
  }
  if (event.key === "Enter") {
    return event.shiftKey ? null : "send";
  }
  var key = historyLetter(event);
  if (key === "k" && !event.shiftKey) {
    return "link";
  }
  return key === "h" && event.shiftKey ? "source" : null;
}

// GNOME's list and quote keys, Ctrl+Shift+7, 8 and 9, by the physical key so
// a layout with symbols on the digits works too.
var BLOCK_KEYS = {
  Digit7: ["insertOrderedList", null],
  Digit8: ["insertUnorderedList", null],
  Digit9: ["formatBlock", "blockquote"],
};

// GNOME's Ctrl+B, I and U, run as commands so they join this page's undo
// history like the toolbar's.
var STYLE_KEYS = { b: "bold", i: "italic", u: "underline" };

function formatCommandFor(event) {
  if (!event.ctrlKey || event.altKey || event.metaKey || event.isComposing) {
    return null;
  }
  if (event.shiftKey) {
    return BLOCK_KEYS[event.code] || null;
  }
  var style = STYLE_KEYS[historyLetter(event)];
  return style ? [style, null] : null;
}

// A composer tool's Ctrl+Shift+letter, when the page gave that letter.
function toolLetterFor(event) {
  if (!event.ctrlKey || !event.shiftKey || event.altKey || event.metaKey || event.isComposing) {
    return null;
  }
  var key = historyLetter(event);
  return key !== "" && toolLetters.indexOf(key) !== -1 ? key : null;
}

function onDesktopKey(event) {
  // Already handled in the capture phase above (Escape ending an image
  // resize, undo and redo).
  if (event.defaultPrevented) {
    return;
  }
  var letter = toolLetterFor(event);
  if (letter !== null) {
    event.preventDefault();
    sendToHost({ type: "key", key: "tool", letter: letter });
    return;
  }
  var command = formatCommandFor(event);
  if (command) {
    event.preventDefault();
    window.alcedoCompose.exec(command[0], command[1]);
    return;
  }
  var name = hostKeyFor(event);
  if (name !== null) {
    event.preventDefault();
    sendToHost({ type: "key", key: name });
  }
}

if (FRAME_HOST_ORIGIN !== null) {
  editor.addEventListener("keydown", onDesktopKey);
  window.addEventListener("message", function (event) {
    if (event.source !== window.parent || event.origin !== FRAME_HOST_ORIGIN) {
      return;
    }
    runHostCall(event.data);
  });
}

document.execCommand("defaultParagraphSeparator", false, "div");
historyReset();
if (FRAME_HOST_ORIGIN !== null) {
  sendToHost({ type: "ready" });
}
