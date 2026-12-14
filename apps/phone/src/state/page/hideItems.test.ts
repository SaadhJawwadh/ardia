import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const hideItemsSource = readFileSync(
  fileURLToPath(new URL("../../../../../packages/phone/android/src/main/assets/ardia-browser/hide-items.js", import.meta.url)),
  "utf8",
);

function mountPicker(html: string, initialSelectors: string[] = [], token = "11111111-2222-4333-8444-555555555555") {
  const dom = new JSDOM(`<!doctype html><html><head></head><body>${html}</body></html>`, {
    runScripts: "outside-only",
    url: "https://news.example/article",
  });
  const doc = dom.window.document;
  const posted: Array<{ type: string; token: string; selectors?: string[] }> = [];
  (dom.window as unknown as { ardiaPage: { postMessage: (msg: string) => void } }).ardiaPage = {
    postMessage: (msg: string) => {
      posted.push(JSON.parse(msg));
    },
  };

  let capturedShadow: ShadowRoot | null = null;
  const originalAttach = dom.window.Element.prototype.attachShadow;
  dom.window.Element.prototype.attachShadow = function (init: ShadowRootInit) {
    const shadow = originalAttach.call(this, init);
    if ((this as HTMLElement).id === "ardia-hide-items-host") capturedShadow = shadow;
    return shadow;
  };

  for (const el of doc.querySelectorAll("*")) {
    (el as HTMLElement).getBoundingClientRect = () =>
      ({ left: 10, top: 20, width: 120, height: 40, right: 130, bottom: 60, x: 10, y: 20, toJSON: () => ({}) }) as DOMRect;
  }

  dom.window.eval(`(${hideItemsSource})(${JSON.stringify(token)}, ${JSON.stringify(initialSelectors)})`);
  assert.ok(capturedShadow, "picker should attach its shadow root");
  const shadow = capturedShadow as ShadowRoot;
  const button = (label: string) =>
    Array.from(shadow.querySelectorAll("button")).find((btn) => btn.textContent === label) as HTMLButtonElement;
  const clickElement = (el: Element) => {
    const event = new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, composed: true });
    el.dispatchEvent(event);
    return event;
  };

  return { dom, doc, shadow, posted, button, clickElement };
}

test("picker previews tapped element, hides on Hide or second tap, undoes, and commits on Done", () => {
  const { doc, shadow, posted, button, clickElement } = mountPicker(
    '<div id="ad-banner" class="promo">Ad</div><main><p class="copy">Story</p><aside class="newsletter">Signup</aside></main>',
    ["#existing"],
  );

  const styleAtStart = doc.getElementById("ardia-hidden-items") as HTMLStyleElement;
  assert.ok(styleAtStart);
  assert.equal(styleAtStart.textContent, "#existing{display:none!important}");
  assert.equal(button("Hide").disabled, true);
  assert.equal(button("Undo").disabled, true);

  const ad = doc.getElementById("ad-banner")!;
  const firstTap = clickElement(ad);
  assert.equal(firstTap.defaultPrevented, true);
  assert.equal(button("Hide").disabled, false);
  assert.equal((shadow.querySelector(".highlight") as HTMLElement).style.display, "block");

  button("Hide").click();
  assert.equal(button("Undo").disabled, false);
  assert.match(doc.getElementById("ardia-hidden-items")!.textContent!, /#ad-banner\{display:none!important\}/);

  const aside = doc.querySelector("aside.newsletter")!;
  clickElement(aside);
  clickElement(aside);
  assert.equal(button("Undo").disabled, false);

  button("Undo").click();
  assert.doesNotMatch(doc.getElementById("ardia-hidden-items")!.textContent!, /aside/);
  assert.match(doc.getElementById("ardia-hidden-items")!.textContent!, /#ad-banner/);

  button("Done").click();
  assert.equal(doc.getElementById("ardia-hide-items-host"), null);
  assert.deepEqual(posted, [
    { type: "ardiaHideItems:commit", token: "11111111-2222-4333-8444-555555555555", selectors: ["#ad-banner"] },
  ]);
  assert.match(doc.getElementById("ardia-hidden-items")!.textContent!, /#existing/);
  assert.match(doc.getElementById("ardia-hidden-items")!.textContent!, /#ad-banner/);
});

test("picker Cancel discards pending hides, restores initial style, and posts cancel", () => {
  const { doc, posted, button, clickElement } = mountPicker('<section id="popup">Subscribe</section>', ["#saved"]);

  clickElement(doc.getElementById("popup")!);
  button("Hide").click();
  assert.match(doc.getElementById("ardia-hidden-items")!.textContent!, /#popup/);

  button("Cancel").click();
  assert.equal(doc.getElementById("ardia-hide-items-host"), null);
  assert.equal(doc.getElementById("ardia-hidden-items")!.textContent, "#saved{display:none!important}");
  assert.deepEqual(posted, [{ type: "ardiaHideItems:cancel", token: "11111111-2222-4333-8444-555555555555" }]);
});

test("picker ignores taps on html and body and filters unsafe initial selectors", () => {
  const { doc, button, clickElement } = mountPicker('<div class="box">Item</div>', ["body", "html", ".ok{bad}", ".good"]);

  assert.equal(doc.getElementById("ardia-hidden-items")!.textContent, ".good{display:none!important}");
  clickElement(doc.body);
  assert.equal(button("Hide").disabled, true);
  clickElement(doc.documentElement);
  assert.equal(button("Hide").disabled, true);
});

test("picker neutralizes root CSS zoom and blocks form submissions", () => {
  const dom = new JSDOM(
    '<!doctype html><html><head></head><body><form id="f"><button id="sub" type="submit">Go</button></form></body></html>',
    { runScripts: "outside-only", url: "https://news.example/article" },
  );
  const doc = dom.window.document;
  const origGetComputedStyle = dom.window.getComputedStyle.bind(dom.window);
  dom.window.getComputedStyle = ((el: Element, pseudo?: string | null) => {
    const style = origGetComputedStyle(el, pseudo);
    if (el === doc.documentElement) {
      return new Proxy(style, {
        get(target, prop, receiver) {
          if (prop === "getPropertyValue") return (name: string) => (name === "zoom" ? "2" : target.getPropertyValue(name));
          return Reflect.get(target, prop, receiver);
        },
      });
    }
    return style;
  }) as typeof dom.window.getComputedStyle;
  const applied: Record<string, string> = {};
  const origSetProperty = dom.window.CSSStyleDeclaration.prototype.setProperty;
  dom.window.CSSStyleDeclaration.prototype.setProperty = function (name: string, value: string | null, priority?: string) {
    if (name === "zoom" && value !== null) applied[name] = value;
    return origSetProperty.call(this, name, value, priority);
  };
  dom.window.eval(`(${hideItemsSource})("t", [])`);
  const host = doc.getElementById("ardia-hide-items-host") as HTMLElement;
  assert.ok(host);
  assert.equal(applied.zoom, "0.5");
  const sub = doc.getElementById("f")!;
  const submitEvent = new dom.window.Event("submit", { bubbles: true, cancelable: true });
  sub.dispatchEvent(submitEvent);
  assert.equal(submitEvent.defaultPrevented, true);
});
