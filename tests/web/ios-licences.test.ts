import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { readNotices } from "../../src-ios/licences.ts";

test("las licencias se leen sin marcas ni líneas cortadas", () => {
  assert.deepEqual(readNotices("# Avisos\n\n## `algo`\n\nUsa [algo](https://x.example),\nde alguien:\n\n```\nMIT License\n\nLínea uno\nlínea dos\n```\n\n- una\n- otra\n  sigue\n"), [
    { title: true, text: "Avisos" },
    { title: true, text: "algo" },
    { title: false, text: "Usa algo (https://x.example), de alguien:" },
    { title: false, text: "MIT License" },
    { title: false, text: "Línea uno línea dos" },
    { title: false, text: "- una\n- otra\n  sigue" },
  ]);
});

test("las de verdad: lo que la app lleva dentro, y ninguna marca suelta", () => {
  const notices = readNotices(readFileSync(new URL("../../THIRD_PARTY_NOTICES.md", import.meta.url), "utf8"));
  assert.ok(notices.some(({ title, text }) => title && text === "o2cloud-cli"));
  assert.ok(notices.some(({ text }) => text.includes("Permission is hereby granted, free of charge, to any person obtaining a copy of this software")));
  assert.ok(!notices.some(({ text }) => /```|^#/m.test(text)));
});
