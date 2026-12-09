import assert from "node:assert/strict";
import test from "node:test";
import { closeAllTabs, deckOrder, deleteArchived, emptyTabs, launchTabs, openTab, reopenLastClosed, restoreArchived, selectTab, type TabsData } from "./tabsState.ts";
import type { BrowserTab } from "./tabModels.ts";

test("undoing Close All puts the tabs back in the deck order they had, with the front card in front", () => {
  let data: TabsData = emptyTabs();
  const [a, b, c, d] = ["a", "b", "c", "d"].map((name, at) => {
    const made = openTab(data, { url: `https://${name}.example/`, origin: "typed", isPrivate: false }, at + 1, `T-${name}`);
    data = made.change.data;
    return made.tab;
  }) as [BrowserTab, BrowserTab, BrowserTab, BrowserTab];
  for (const [at, tab] of [d, a, c, b].entries()) data = selectTab(data, tab.id, 10 + at).data;
  const order = (shown: TabsData) => deckOrder(shown).map((tab) => tab.id);
  assert.deepEqual(order(data), [d.id, a.id, c.id, b.id]);

  const { change } = reopenLastClosed(closeAllTabs(data, 20).data, 30);

  assert.deepEqual(order(change.data), [d.id, a.id, c.id, b.id]);
  assert.equal(change.data.selectedId, b.id);
});

for (const manuallyRestored of ["b", "a"]) {
  test(`Close All Undo preserves deck order and selection after restoring ${manuallyRestored} from Archive`, () => {
    let data = emptyTabs();
    for (const [index, id] of ["a", "b", "c", "d"].entries()) {
      data = openTab(data, { url: `https://${id}.example/`, origin: "typed", isPrivate: false }, index + 1, id).change.data;
    }
    const order = ["d", "a", "c", "b"];
    for (const [index, id] of order.entries()) data = selectTab(data, id, 10 + index).data;
    assert.deepEqual(deckOrder(data).map((tab) => tab.id), order);
    const closed = closeAllTabs(data, 20);
    const archived = closed.put.find((tab) => tab.id === manuallyRestored)!;
    const restored = restoreArchived(closed.data, archived, 21);
    const { change, reopened } = reopenLastClosed(restored.data, 30);

    assert.deepEqual(deckOrder(change.data).map((tab) => tab.id), order);
    assert.equal(change.data.selectedId, "b");
    assert.equal(change.data.open.length, 4);
    assert.equal(change.data.archivedCount, 0);
    assert.equal(reopened.length, 3);
    assert.ok(reopened.every((tab) => tab.id !== manuallyRestored));
    const persisted = new Map([...closed.put, ...restored.put, ...change.put].map((tab) => [tab.id, tab]));
    assert.deepEqual(change.data.open, change.data.open.map((tab) => persisted.get(tab.id)));
    const relaunched = launchTabs([...persisted.values()], 0);
    assert.deepEqual(deckOrder(relaunched).map((tab) => tab.id), order);
    assert.equal(relaunched.selectedId, "b");
    assert.deepEqual(deckOrder(change.data).map((tab) => tab.lastActive), [27, 28, 29, 30]);
  });
}

test("Close All Undo selects the highest ranked survivor when the front tab was deleted and another was restored", () => {
  let data = emptyTabs();
  for (const [index, id] of ["a", "b", "c", "d"].entries()) {
    data = openTab(data, { url: `https://${id}.example/`, origin: "typed", isPrivate: false }, index + 1, id).change.data;
  }
  for (const [index, id] of ["d", "a", "c", "b"].entries()) data = selectTab(data, id, 10 + index).data;
  assert.deepEqual(deckOrder(data).map((tab) => tab.id), ["d", "a", "c", "b"]);
  assert.equal(data.selectedId, "b");
  const closed = closeAllTabs(data, 20);
  const deleted = deleteArchived(closed.data, ["b"]);
  const restored = restoreArchived(deleted.data, closed.put.find((tab) => tab.id === "c")!, 21);
  const { change, reopened } = reopenLastClosed(restored.data, 30);

  assert.deepEqual(deckOrder(change.data).map((tab) => tab.id), ["d", "a", "c"]);
  assert.equal(change.data.selectedId, "c");
  assert.deepEqual(deckOrder(change.data).map((tab) => tab.lastActive), [28, 29, 30]);
  assert.deepEqual(reopened.map((tab) => tab.id), ["a", "d"]);
  assert.equal(change.data.archivedCount, 0);
  const persisted = new Map(closed.put.map((tab) => [tab.id, tab]));
  for (const id of deleted.remove) persisted.delete(id);
  for (const tab of [...restored.put, ...change.put]) persisted.set(tab.id, tab);
  assert.deepEqual(change.data.open, change.data.open.map((tab) => persisted.get(tab.id)));
  const relaunched = launchTabs([...persisted.values()], 0);
  assert.deepEqual(deckOrder(relaunched).map((tab) => tab.id), ["d", "a", "c"]);
  assert.equal(relaunched.selectedId, "c");
  assert.deepEqual(deckOrder(relaunched).map((tab) => tab.lastActive), [28, 29, 30]);
});
