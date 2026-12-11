// Unit tests for src/transfers.ts (M4 Task 11): plain node (`node --test`), TypeScript by type stripping.
// Run from the repo root: node --test apps/desktop/scripts/transfers.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { airtime, applyTransfer, emptyTransfers, fileKind, fileOnLink, isFinal, loadTransfers, receivedFiles, shownName } from "../src/transfers.ts";

const v = (id, over = {}) => ({
  id,
  direction: "out",
  peer: "SIM1",
  originalName: `${id}.txt`,
  savedName: null,
  size: 1000,
  wireSize: 600,
  state: "sending",
  bytesDone: 0,
  etaS: null,
  reason: null,
  offerExpiresS: null,
  createdUtc: "2026-11-22T10:00:00Z",
  ...over,
});

test("events_update_by_id", () => {
  const s = emptyTransfers();
  applyTransfer(s, v("a", { state: "waiting" }));
  applyTransfer(s, v("b", { direction: "in", state: "offered" }));
  applyTransfer(s, v("a", { state: "sending", bytesDone: 100 }));
  assert.equal(Object.keys(s.byId).length, 2);
  assert.equal(s.byId.a.state, "sending");
  assert.equal(s.byId.a.bytesDone, 100);
  assert.equal(s.byId.b.state, "offered");
});

test("progress_never_goes_backwards", () => {
  const s = emptyTransfers();
  applyTransfer(s, v("a", { bytesDone: 400 }));
  applyTransfer(s, v("a", { bytesDone: 200, etaS: 9 }));
  assert.equal(s.byId.a.bytesDone, 400, "a late, smaller progress report is not shown");
  assert.equal(s.byId.a.etaS, 9, "the rest of the update still applies");
});

test("final_states_are_final", () => {
  const s = emptyTransfers();
  applyTransfer(s, v("a", { state: "complete", bytesDone: 600 }));
  assert.equal(applyTransfer(s, v("a", { state: "sending", bytesDone: 300 })), false);
  assert.equal(s.byId.a.state, "complete");
  for (const st of ["complete", "rejected", "cancelled", "failed", "interrupted"]) assert.ok(isFinal(st), st);
  for (const st of ["offered", "waiting", "sending", "receiving", "verifying"]) assert.ok(!isFinal(st), st);
});

test("airtime_in_words", () => {
  assert.deepEqual(airtime(42), { key: "files.airtime.seconds", n: 42 });
  assert.deepEqual(airtime(60), { key: "files.airtime.minutes", n: 1 });
  assert.deepEqual(airtime(719), { key: "files.airtime.minutes", n: 12 });
  assert.deepEqual(airtime(7200), { key: "files.airtime.hours", n: 2 });
});

test("helpers", async () => {
  const { formatSize, isPhotoName, reasonKey, offerAirtimeS } = await import("../src/transfers.ts");
  assert.equal(formatSize(812), "812 B");
  assert.equal(formatSize(4800), "4.7 KB");
  assert.equal(formatSize(1048576), "1.0 MB");
  assert.ok(isPhotoName("IMG_001.JPG") && isPhotoName("scan.png") && isPhotoName("a.webp") && !isPhotoName("notes.txt"));
  assert.equal(reasonKey("too large"), "files.reason.tooLarge");
  assert.equal(reasonKey("declined"), "files.reason.declined");
  assert.equal(reasonKey("accept failed"), "files.reason.writeFailed", "accepted, then could not be saved");
  assert.equal(reasonKey("hash_mismatch: declared ab got cd"), null, "an engine's own words are shown as they are");
  assert.equal(offerAirtimeS(1900, "BW500"), 110, "19 B/s nominal plus framing");
  assert.equal(offerAirtimeS(1150, "BW2300"), 11);
});

// The Files page (owner, 1 Dec): files received from other stations only.
test("received_files_are_the_completed_incoming_ones_newest_first", () => {
  const s = emptyTransfers();
  loadTransfers(s, [
    v("new-in", { direction: "in", state: "complete", peer: "ZS6ABC", originalName: "map.png" }),
    v("out-done", { state: "complete" }),
    v("in-failed", { direction: "in", state: "failed" }),
    v("in-cut", { direction: "in", state: "interrupted" }),
    v("in-offer", { direction: "in", state: "offered" }),
    v("in-moving", { direction: "in", state: "receiving" }),
    v("old-in", { direction: "in", state: "complete", peer: "SIM1", originalName: "log.txt", savedName: "log (1).txt" }),
  ]);
  assert.deepEqual(receivedFiles(s, "").map((x) => x.id), ["new-in", "old-in"]);
});

test("received_files_are_searched_by_name_saved_name_and_callsign", () => {
  const s = emptyTransfers();
  loadTransfers(s, [
    v("a", { direction: "in", state: "complete", peer: "ZS6ABC", originalName: "map.png" }),
    v("b", { direction: "in", state: "complete", peer: "SIM1", originalName: "log.txt", savedName: "log (1).txt" }),
  ]);
  assert.deepEqual(receivedFiles(s, "MAP").map((x) => x.id), ["a"]);
  assert.deepEqual(receivedFiles(s, "zs6").map((x) => x.id), ["a"]);
  assert.deepEqual(receivedFiles(s, "(1)").map((x) => x.id), ["b"]);
  assert.deepEqual(receivedFiles(s, "  ").map((x) => x.id), ["a", "b"]);
  assert.deepEqual(receivedFiles(s, "nothing").map((x) => x.id), []);
});

test("a received file shows the name it was saved under", () => {
  assert.equal(shownName(v("a", { originalName: "log.txt", savedName: "log (1).txt" })), "log (1).txt");
  assert.equal(shownName(v("b", { originalName: "log.txt", savedName: null })), "log.txt");
});

test("file_kind_by_extension", () => {
  assert.equal(fileKind("photo.JPG"), "image");
  assert.equal(fileKind("chart.webp"), "image");
  assert.equal(fileKind("report.pdf"), "pdf");
  assert.equal(fileKind("notes.docx"), "document");
  assert.equal(fileKind("table.csv"), "sheet");
  assert.equal(fileKind("log.txt"), "text");
  assert.equal(fileKind("qso.adi"), "text");
  assert.equal(fileKind("pack.zip"), "archive");
  assert.equal(fileKind("pack.tar.gz"), "archive");
  assert.equal(fileKind("voice.ogg"), "audio");
  assert.equal(fileKind("clip.mp4"), "video");
  assert.equal(fileKind("setup.exe"), "other");
  assert.equal(fileKind("README"), "other");
  assert.equal(fileKind(".hidden"), "other");
});

test("a_file_on_the_link_is_one_not_yet_ended_with_that_peer", () => {
  const s = emptyTransfers();
  applyTransfer(s, v("done", { state: "complete" }));
  applyTransfer(s, v("other", { peer: "ZS1XYZ", state: "sending" }));
  assert.equal(fileOnLink(s, "SIM1"), false);
  applyTransfer(s, v("in", { direction: "in", state: "receiving" }));
  assert.equal(fileOnLink(s, "SIM1"), true);
  applyTransfer(s, v("in", { direction: "in", state: "cancelled" }));
  assert.equal(fileOnLink(s, "SIM1"), false);
});

