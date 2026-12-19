const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");

const qml = readFileSync(join(__dirname, "../Main.qml"), "utf8");
const binding = qml.match(/readonly property var appDeckPage: \{([\s\S]*?)\n    \}/)[1];
const activePage = new Function("hub", "hubLayout", "pcConnected", binding);
const wow = { id: "wow", program: "Wow.exe" };
const other = { id: "other", program: "Other.exe" };
const layout = { pages: [{ id: "deck" }, wow, other] };

function page(foreground, running_profiles, connected = true, deck = layout) {
    return activePage({ metrics: [{ foreground, running_profiles }] }, deck, connected);
}

test("WOW deck stays active when WOW loses focus or is minimized", () => {
    assert.equal(page("wow.EXE", ["Wow.exe"]), wow);
    assert.equal(page("Other.exe", ["WOW.EXE", "Other.exe"]), wow);
    assert.equal(page(null, ["Wow.exe"]), wow);
});

test("WOW exit restores normal foreground selection or the default deck", () => {
    assert.equal(page("Other.exe", ["Other.exe"]), other);
    assert.equal(page("explorer.exe", []), null);
    assert.equal(page(null, []), null);
});

test("legacy connector, missing layout and disconnected PC are handled", () => {
    assert.equal(page("Wow.exe", null), wow);
    assert.equal(page("explorer.exe", null), null);
    assert.equal(page("Other.exe", ["Wow.exe"], false), null);
    assert.equal(page("Other.exe", ["Wow.exe"], true, null), null);
});
