import { expect, test } from "@playwright/test";
import { alignMergeInput } from "../src/lib/shell/mergeInput";
import { MergeDocument, mergeConflictMark } from "../src/lib/shell/mergeLayout";
import type { MergePiece } from "../src/lib/shell/types";

test("merge rows align unequal sources, preserving blank lines, pick order and CRLF", () => {
  const working = "first\r\n<<<<<<< HEAD\r\nmine\r\n=======\r\nyours\r\n\r\nlast theirs\r\n>>>>>>> topic\r\nafter\r\n";
  const pieces: MergePiece[] = [
    { kind: "text", text: "first\r" },
    { kind: "hunk", ours: "mine\r", theirs: "yours\r\n\r\nlast theirs\r", pick: "none" },
    { kind: "text", text: "after\r\n" },
  ];
  const model = new MergeDocument(pieces, working);
  expect(model.lineCount).toBe(5);
  expect(model.text()).toBe("first\r\n" + mergeConflictMark + "\r\nafter\r\n");
  expect(model.visible("ours", 1, 4)[0].rows.map((row) => row.kind)).toEqual(["ours", "padding", "padding"]);
  expect(model.visible("theirs", 1, 4)[0].rows.map((row) => row.number)).toEqual([2, 3, 4]);
  model.toggle(1, "ours", 0);
  model.toggle(1, "theirs", 1);
  model.toggle(1, "theirs", 2);
  expect(model.text()).toBe("first\r\nmine\r\n\r\nlast theirs\r\nafter\r\n");
  model.editLine(1, 2, "edited\nadded\nanother");
  expect(model.lineCount).toBe(7);
  expect(model.visible("result", 6, 7)[0].rows[0].number).toBe(7);
  const restored = new MergeDocument(pieces, working, model.drafts());
  expect(restored.text()).toBe("first\r\nmine\r\n\r\nedited\r\nadded\r\nanother\r\nafter\r\n");
  expect(restored.hasEdit(1)).toBe(true);
});

test("a large merge hunk stores ranges and renders only the requested rows", () => {
  const text = Array.from({ length: 25_000 }, (_, index) => "line " + index).join("\n");
  const pieces: MergePiece[] = [{ kind: "hunk", ours: "ours", theirs: text, pick: "none" }];
  const model = new MergeDocument(pieces, text);
  model.toggle(0, "theirs");
  expect(model.text()).toBe(text);
  expect(model.drafts()[0].selection).toEqual([{ side: "theirs", start: 0, end: 25_000 }]);
  model.toggle(0, "theirs", 12_000);
  model.toggle(0, "ours", 0);
  const visible = model.visible("result", 11_999, 12_002);
  expect(visible[0].rows.map((row) => row.text)).toEqual(["line 11999", "line 12001", "line 12002"]);
  expect(model.visible("result", 24_999, 25_000)[0].rows[0].text).toBe("ours");
  expect(model.drafts()[0].selection).toHaveLength(3);
});

test("combined merge context preserves branch line numbers and automatic changes", () => {
  const working = "start\nlocal only\nafter\n<<<<<<< HEAD\nmain\n=======\ntopic\n>>>>>>> topic\nend\n";
  const sides = {
    ours: "start\nlocal only\nafter\nmain\nend\n",
    theirs: "start\nafter\ntopic\nend\n",
    working,
    combined: [
      "diff --combined file", "@@@ -1,5 -1,4 +1,9 @@@", "  start", " +local only", "  after",
      "++<<<<<<< HEAD", " +main", "++=======", "+ topic", "++>>>>>>> topic", "  end", "",
    ].join("\n"),
  };
  const pieces: MergePiece[] = [
    { kind: "text", text: "start\nlocal only\nafter" },
    { kind: "hunk", ours: "main", theirs: "topic", pick: "theirs", oursLines: 1, theirsLines: 1, markers: [3, 7] },
    { kind: "text", text: "end\n" },
  ];
  const model = new MergeDocument(alignMergeInput(sides, pieces), working);
  expect(model.visible("ours", 1, 2)[0].rows[0]).toMatchObject({ text: "local only", kind: "add-ours", number: 2 });
  expect(model.visible("theirs", 1, 2)[0].rows[0].kind).toBe("padding");
  expect(model.visible("theirs", 3, 4)[0].rows[0]).toMatchObject({ text: "topic", number: 3 });
  expect(model.visible("ours", 3, 4)[0].rows[0]).toMatchObject({ text: "main", number: 4 });
  expect(model.text()).toBe("start\nlocal only\nafter\ntopic\nend\n");
  expect(alignMergeInput({ ...sides, ours: sides.ours.replace("main", "new file") }, pieces)).toBe(pieces);
});
