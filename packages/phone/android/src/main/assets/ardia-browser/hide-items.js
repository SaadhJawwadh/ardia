(token, initialSelectors) => {
  if (window !== window.top) return;
  if (typeof window.__ardiaHideItemsCleanup === "function") {
    try {
      window.__ardiaHideItemsCleanup(false);
    } catch (e) {}
  }

  const STYLE_ID = "ardia-hidden-items";
  const HOST_ID = "ardia-hide-items-host";
  const MAX_LEN = 256;
  const BRIDGE = window.ardiaPage;

  const isSafeSelector = (raw) => {
    if (typeof raw !== "string") return false;
    const s = raw.trim();
    if (!s || s.length > MAX_LEN) return false;
    if (/[\x00-\x1f\x7f{};@<]/.test(s) || s.includes("/*") || s.includes("*/")) return false;
    if (/javascript:|vbscript:|data:|expression\s*\(|url\s*\(/i.test(s)) return false;
    const lower = s.toLowerCase();
    if (lower === "html" || lower === "body" || lower === "head" || lower === "*" || lower === ":root" || lower === ":host") return false;
    try {
      document.querySelectorAll(s);
      return true;
    } catch (e) {
      return false;
    }
  };

  const committedSelectors = Array.isArray(initialSelectors) ? initialSelectors.filter(isSafeSelector) : [];
  const pendingSelectors = [];

  const syncStyle = (selectors) => {
    const css = selectors.map((sel) => `${sel}{display:none!important}`).join("\n");
    let style = document.getElementById(STYLE_ID);
    if (!css) {
      if (style) style.remove();
      return;
    }
    const parent = document.head || document.documentElement;
    if (!parent) return;
    if (!style) {
      style = document.createElement("style");
      style.id = STYLE_ID;
      parent.appendChild(style);
    }
    style.textContent = css;
  };

  const currentSelectors = () => {
    const seen = new Set();
    const all = [];
    for (const sel of committedSelectors) {
      if (!seen.has(sel)) {
        seen.add(sel);
        all.push(sel);
      }
    }
    for (const sel of pendingSelectors) {
      if (!seen.has(sel)) {
        seen.add(sel);
        all.push(sel);
      }
    }
    return all;
  };

  const queryCount = (selector) => {
    try {
      return document.querySelectorAll(selector).length;
    } catch (e) {
      return 0;
    }
  };

  const escapeIdent = (value) => {
    if (typeof CSS !== "undefined" && typeof CSS.escape === "function") return CSS.escape(value);
    return String(value).replace(/([^a-zA-Z0-9_-])/g, "\\$1");
  };

  const buildSelector = (target, hostEl) => {
    if (!target || target.nodeType !== 1) return null;
    if (target === document.documentElement || target === document.body || target === document.head) return null;
    if (target === hostEl || (hostEl && hostEl.contains(target))) return null;

    const segments = [];
    let current = target;
    let depth = 0;

    while (current && current.nodeType === 1 && depth < 6) {
      if (current === document.documentElement) break;
      const tag = (current.tagName || "").toLowerCase();
      if (!/^[a-z][a-z0-9-]*$/.test(tag)) return null;

      if (current === document.body) {
        if (segments.length > 0) {
          const candidate = `body > ${segments.join(" > ")}`;
          if (isSafeSelector(candidate) && queryCount(candidate) === 1) return candidate;
        }
        break;
      }

      if (current.id) {
        const idSelector = `#${escapeIdent(current.id)}`;
        if (isSafeSelector(idSelector) && queryCount(idSelector) === 1) {
          const candidate = segments.length > 0 ? `${idSelector} > ${segments.join(" > ")}` : idSelector;
          if (isSafeSelector(candidate)) return candidate;
        }
      }

      const parent = current.parentElement;
      let nthSuffix = "";
      if (parent) {
        let sameTag = 0;
        let index = 0;
        for (const child of parent.children) {
          if (child.tagName === current.tagName) {
            sameTag += 1;
            if (child === current) index = sameTag;
          }
        }
        if (sameTag > 1 && index > 0) nthSuffix = `:nth-of-type(${index})`;
      }

      const classes = [];
      if (current.classList) {
        for (const cls of current.classList) {
          if (classes.length >= 2) break;
          if (cls && cls.length <= 40 && !/[\x00-\x1f\x7f]/.test(cls)) {
            classes.push(`.${escapeIdent(cls)}`);
          }
        }
      }

      const rich = `${tag}${classes.join("")}${nthSuffix}`;
      const plain = `${tag}${nthSuffix}`;
      const picked = rich.length <= 80 && isSafeSelector(rich) ? rich : plain;
      segments.unshift(picked);

      const candidate = segments.join(" > ");
      if (candidate.length <= MAX_LEN && isSafeSelector(candidate) && queryCount(candidate) === 1) {
        return candidate;
      }

      current = parent;
      depth += 1;
    }

    while (segments.length > 0) {
      const candidate = segments.join(" > ");
      if (candidate.length <= MAX_LEN && isSafeSelector(candidate)) return candidate;
      segments.shift();
    }
    return null;
  };

  const host = document.createElement("div");
  host.id = HOST_ID;
  host.style.cssText = "all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647;";

  const shadow = host.attachShadow({ mode: "closed" });
  const uiStyle = document.createElement("style");
  uiStyle.textContent = [
    ".highlight{position:fixed;border:2px solid #2563eb;background:rgba(37,99,235,0.18);border-radius:10px;box-sizing:border-box;pointer-events:none;display:none;transition:top 80ms ease-out,left 80ms ease-out,width 80ms ease-out,height 80ms ease-out;}",
    ".bar{position:fixed;left:50%;bottom:calc(18px + env(safe-area-inset-bottom,0px));transform:translateX(-50%);pointer-events:auto;display:flex;align-items:center;gap:6px;padding:7px 10px;border-radius:9999px;background:rgba(24,24,27,0.94);color:#f4f4f5;font:500 13px/1.2 -apple-system,BlinkMacSystemFont,Roboto,sans-serif;box-shadow:0 10px 30px rgba(0,0,0,0.38);max-width:calc(100vw - 24px);box-sizing:border-box;}",
    ".status{padding:0 6px;color:#d4d4d8;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:130px;}",
    "button{appearance:none;border:0;border-radius:9999px;padding:8px 12px;font:600 13px/1 -apple-system,BlinkMacSystemFont,Roboto,sans-serif;cursor:pointer;white-space:nowrap;touch-action:manipulation;}",
    "button:disabled{opacity:0.4;cursor:default;}",
    ".ghost{background:rgba(255,255,255,0.12);color:#f4f4f5;}",
    ".hideBtn{background:#ef4444;color:#ffffff;}",
    ".doneBtn{background:#2563eb;color:#ffffff;}",
  ].join("");

  const highlight = document.createElement("div");
  highlight.className = "highlight";

  const bar = document.createElement("div");
  bar.className = "bar";
  bar.setAttribute("role", "toolbar");

  const status = document.createElement("span");
  status.className = "status";

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "ghost";
  cancelBtn.textContent = "Cancel";

  const undoBtn = document.createElement("button");
  undoBtn.type = "button";
  undoBtn.className = "ghost";
  undoBtn.textContent = "Undo";

  const hideBtn = document.createElement("button");
  hideBtn.type = "button";
  hideBtn.className = "hideBtn";
  hideBtn.textContent = "Hide";

  const doneBtn = document.createElement("button");
  doneBtn.type = "button";
  doneBtn.className = "doneBtn";
  doneBtn.textContent = "Done";

  bar.append(status, undoBtn, hideBtn, cancelBtn, doneBtn);
  shadow.append(uiStyle, highlight, bar);

  let selectedElement = null;
  let selectedSelector = null;
  let cleanedUp = false;

  const updateUi = () => {
    if (selectedElement && (!selectedElement.isConnected || !selectedSelector)) {
      selectedElement = null;
      selectedSelector = null;
    }
    if (selectedElement) {
      const rect = selectedElement.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        const hostRect = host.getBoundingClientRect();
        const sx = host.offsetWidth > 0 && hostRect.width > 0 ? hostRect.width / host.offsetWidth : 1;
        const sy = host.offsetHeight > 0 && hostRect.height > 0 ? hostRect.height / host.offsetHeight : 1;
        highlight.style.display = "block";
        highlight.style.left = `${(rect.left - hostRect.left) / sx}px`;
        highlight.style.top = `${(rect.top - hostRect.top) / sy}px`;
        highlight.style.width = `${rect.width / sx}px`;
        highlight.style.height = `${rect.height / sy}px`;
      } else {
        highlight.style.display = "none";
      }
    } else {
      highlight.style.display = "none";
    }
    hideBtn.disabled = !selectedElement || !selectedSelector;
    undoBtn.disabled = pendingSelectors.length === 0;
    if (selectedElement && selectedSelector) {
      status.textContent = "Tap Hide";
    } else if (pendingSelectors.length > 0) {
      status.textContent = `${pendingSelectors.length} hidden`;
    } else {
      status.textContent = "Tap item";
    }
  };

  const hideSelected = () => {
    if (!selectedElement || !selectedSelector) return;
    if (isSafeSelector(selectedSelector) && !pendingSelectors.includes(selectedSelector)) {
      pendingSelectors.push(selectedSelector);
      syncStyle(currentSelectors());
    }
    selectedElement = null;
    selectedSelector = null;
    updateUi();
  };

  const isFromHost = (event) => {
    const path = typeof event.composedPath === "function" ? event.composedPath() : [];
    return event.target === host || path.includes(host);
  };

  const onClick = (event) => {
    if (isFromHost(event)) return;
    const target = event.target instanceof Element ? event.target : null;
    if (!target || target === document.documentElement || target === document.body || target === document.head) return;
    event.preventDefault();
    event.stopPropagation();
    if (typeof event.stopImmediatePropagation === "function") event.stopImmediatePropagation();

    if (target === selectedElement && selectedSelector) {
      hideSelected();
      return;
    }
    const selector = buildSelector(target, host);
    if (!selector) return;
    selectedElement = target;
    selectedSelector = selector;
    updateUi();
  };

  const onSubmit = (event) => {
    if (isFromHost(event)) return;
    event.preventDefault();
    event.stopPropagation();
  };

  const onViewportChange = () => {
    if (selectedElement) updateUi();
  };

  const postBridge = (type, selectors) => {
    if (!BRIDGE || typeof BRIDGE.postMessage !== "function") return;
    try {
      const payload = selectors ? { type, token, selectors } : { type, token };
      BRIDGE.postMessage(JSON.stringify(payload));
    } catch (e) {}
  };

  const cleanup = (commit) => {
    if (cleanedUp) return;
    cleanedUp = true;
    document.removeEventListener("click", onClick, true);
    document.removeEventListener("submit", onSubmit, true);
    window.removeEventListener("scroll", onViewportChange, true);
    window.removeEventListener("resize", onViewportChange, true);
    window.removeEventListener("pagehide", onPageHide);
    if (window.__ardiaHideItemsCleanup === cleanup) delete window.__ardiaHideItemsCleanup;
    host.remove();
    if (commit) {
      syncStyle(currentSelectors());
      postBridge("ardiaHideItems:commit", pendingSelectors.slice());
    } else {
      pendingSelectors.length = 0;
      syncStyle(committedSelectors);
      postBridge("ardiaHideItems:cancel");
    }
  };

  const onPageHide = () => cleanup(false);

  window.__ardiaHideItemsCleanup = cleanup;

  hideBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    hideSelected();
  });

  undoBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    if (pendingSelectors.length === 0) return;
    pendingSelectors.pop();
    syncStyle(currentSelectors());
    selectedElement = null;
    selectedSelector = null;
    updateUi();
  });

  cancelBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    cleanup(false);
  });

  doneBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    cleanup(true);
  });

  const mount = () => {
    const parent = document.documentElement || document.body;
    if (!parent || cleanedUp) return;
    try {
      const root = document.documentElement;
      const computedZoom = root ? getComputedStyle(root).getPropertyValue("zoom") : "";
      const inlineZoom = root ? root.style.getPropertyValue("zoom") : "";
      const rootZoom = parseFloat(computedZoom || inlineZoom || "1");
      if (Number.isFinite(rootZoom) && rootZoom > 0 && Math.abs(rootZoom - 1) > 0.001) {
        host.style.setProperty("zoom", String(1 / rootZoom));
      }
    } catch (e) {}
    parent.appendChild(host);
    syncStyle(currentSelectors());
    updateUi();
  };

  document.addEventListener("click", onClick, true);
  document.addEventListener("submit", onSubmit, true);
  window.addEventListener("scroll", onViewportChange, true);
  window.addEventListener("resize", onViewportChange, true);
  window.addEventListener("pagehide", onPageHide);

  if (document.documentElement) {
    mount();
  } else {
    document.addEventListener("DOMContentLoaded", mount, { once: true });
  }
}
