// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// The mockup's own switches: appearance mode and overlay state. Both also read
// the query string (?mode=dark&state=palette&embed=1), so a page can be
// screenshotted or framed in a fixed state. The buttons carry data-pick-*
// attributes, not data-mode, so the token selectors never restyle them.
(function () {
  const params = new URLSearchParams(location.search);
  const root = document.documentElement;

  function press(attr, value) {
    document.querySelectorAll(`button[${attr}]`).forEach((b) => {
      b.setAttribute("aria-pressed", String(b.getAttribute(attr) === value));
    });
  }

  function setMode(mode) {
    if (mode === "light" || mode === "dark") root.dataset.mode = mode;
    else delete root.dataset.mode;
    press("data-pick-mode", mode || "system");
  }

  function setState(state) {
    document.body.dataset.state = state || "none";
    press("data-pick-state", state || "none");
  }

  document.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    const mode = b.getAttribute("data-pick-mode");
    const state = b.getAttribute("data-pick-state");
    if (mode) setMode(mode === "system" ? null : mode);
    if (state) setState(state === "none" ? null : state);
  });

  if (params.get("embed")) document.body.classList.add("embed");
  setMode(params.get("mode"));
  setState(params.get("state") || document.body.dataset.state);
})();
