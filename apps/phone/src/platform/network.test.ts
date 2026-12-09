import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";
import ts from "typescript";
import type { network as Network, NetworkEvent } from "@ardia/phone-native/src/network";

function loadNetwork(tokenized = true, available = true) {
  const callbacks: Array<(event: NetworkEvent) => void> = [];
  const stopped: string[] = [];
  let generation = 0;
  let removed = 0;
  const native = {
    isOnline: () => true,
    watch: tokenized ? () => String(++generation) : undefined,
    unwatch: tokenized ? (id: string) => stopped.push(id) : undefined,
    addListener: (_: string, receive: (event: NetworkEvent) => void) => {
      callbacks.push(receive);
      return { remove: () => removed++ };
    },
  };
  const require = createRequire(import.meta.url);
  const source = readFileSync(require.resolve("@ardia/phone-native/src/network.ts"), "utf8");
  const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports: { network?: typeof Network } = {};
  new Function("exports", "require", compiled)(exports, () => ({ requireOptionalNativeModule: () => available ? native : null }));
  return {
    network: exports.network!,
    emit: (event: NetworkEvent) => callbacks.forEach((receive) => receive(event)),
    oldEmit: (event: NetworkEvent) => callbacks[0]!(event),
    stopped,
    removed: () => removed,
    subscriptions: () => callbacks.length,
  };
}

test("network cancellation rejects queued reconnects across replacement watches", () => {
  const fake = loadNetwork();
  let firstCalls = 0;
  let replacementCalls = 0;
  const first = fake.network.addOnlineAgainListener(() => firstCalls++);
  fake.emit({ online: false, watchId: "1" });
  assert.equal(firstCalls, 0);
  first.remove();
  first.remove();
  fake.oldEmit({ online: true, watchId: "1" });
  assert.equal(firstCalls, 0);
  const replacement = fake.network.addOnlineAgainListener(() => replacementCalls++);
  fake.oldEmit({ online: true, watchId: "1" });
  fake.emit({ online: true, watchId: "1" });
  fake.emit({ online: true });
  assert.equal(replacementCalls, 0);
  fake.emit({ online: true, watchId: "2" });
  assert.equal(replacementCalls, 1);
  assert.equal(firstCalls, 0);
  replacement.remove();
  assert.deepEqual(fake.stopped, ["1", "2"]);
  assert.equal(fake.removed(), 2);
});

test("overlapping network listeners receive only their own reconnect and cancel independently", () => {
  const fake = loadNetwork();
  const events: boolean[] = [];
  const first = fake.network.addListener((event) => {
    events.push(event.online);
  });
  let secondCalls = 0;
  const second = fake.network.addOnlineAgainListener(() => secondCalls++);
  assert.equal(fake.subscriptions(), 2);
  fake.emit({ online: false, watchId: "1" });
  fake.emit({ online: true, watchId: "1" });
  assert.deepEqual(events, [false, true]);
  assert.equal(secondCalls, 0);
  first.remove();
  assert.equal(fake.removed(), 1);
  fake.emit({ online: true, watchId: "1" });
  assert.equal(secondCalls, 0);
  fake.emit({ online: true, watchId: "2" });
  assert.equal(secondCalls, 1);
  second.remove();
  assert.equal(fake.removed(), 2);
  assert.deepEqual(fake.stopped, ["1", "2"]);
});

test("network listeners work with the legacy Android bridge and without a native module", () => {
  const fake = loadNetwork(false);
  let calls = 0;
  const subscription = fake.network.addOnlineAgainListener(() => calls++);
  fake.emit({ online: false });
  fake.emit({ online: true });
  assert.equal(calls, 1);
  subscription.remove();
  fake.oldEmit({ online: true });
  assert.equal(calls, 1);
  const missing = loadNetwork(true, false);
  assert.equal(missing.network.isOnline(), true);
  missing.network.addOnlineAgainListener(() => assert.fail()).remove();
});
