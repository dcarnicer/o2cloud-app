import assert from "node:assert/strict";
import { test } from "node:test";

import {
  NO_FILTERS,
  active,
  bounds,
  foldersWithFileFilters,
  pills,
  problem,
  searchRequest,
  without,
  type Filters,
} from "../../src-ios/search-filters.ts";

const filters = (more: Partial<Filters>): Filters => ({ ...NO_FILTERS, ...more });
/** Mediodía de ese día en la hora del teléfono. */
const at = (year: number, month: number, day: number) => new Date(year, month - 1, day, 12);
const ask = (more: Partial<Filters>, query = "", type = "") =>
  searchRequest({ query, type, within: null, filters: filters(more), today: at(2026, 12, 28) });

test("without_text_or_filters_there_is_nothing_to_ask", () => {
  assert.equal(ask({}), null);
  assert.equal(ask({}, "a"), null);
  assert.equal(ask({}, "", "video"), null);
  // Ordenar no es filtrar.
  assert.equal(ask({ order: "size" }), null);
  // Entre dos fechas sin ninguna no filtra nada.
  assert.equal(ask({ date: "range" }), null);
  // Un emoji son dos unidades, pero una letra: el backend pide dos.
  assert.equal(ask({}, "😀"), null);
});

test("text_alone_is_asked_as_before", () => {
  assert.deepEqual(ask({}, "lis"), { query: "lis" });
  assert.deepEqual(searchRequest({ query: "lis", type: "photo", within: "/Viajes", filters: filters({}), today: at(2026, 12, 28) }), {
    query: "lis",
    types: ["photo"],
    within: "/Viajes",
  });
});

test("any_filter_searches_without_text", () => {
  assert.deepEqual(ask({ size: "1G" }, "", "video"), { query: "", types: ["video"], min_size: "1G" });
  assert.deepEqual(ask({ pattern: "  IMG_*.heic " }), { query: "", name: "IMG_*.heic" });
  assert.deepEqual(ask({ date: "year" }, "a"), { query: "a", after: "2026-01-01" });
});

test("relative_dates_count_back_from_the_phones_day", () => {
  assert.deepEqual(bounds(filters({ date: "week" }), at(2026, 1, 3)), { from: "2025-12-27" });
  assert.deepEqual(bounds(filters({ date: "month" }), at(2026, 12, 28)), { from: "2026-11-28" });
  assert.deepEqual(bounds(filters({ date: "month" }), at(2026, 1, 15)), { from: "2025-12-15" });
  // El mes anterior no llega al día 31: el último que tiene.
  assert.deepEqual(bounds(filters({ date: "month" }), at(2026, 3, 31)), { from: "2026-02-28" });
  assert.deepEqual(bounds(filters({ date: "month" }), at(2028, 3, 31)), { from: "2028-02-29" });
  assert.deepEqual(bounds(filters({ date: "year" }), at(2026, 1, 1)), { from: "2026-01-01" });
  // Justo pasada la medianoche del teléfono ya es el día nuevo, sea el que sea en UTC.
  assert.deepEqual(bounds(filters({ date: "week" }), new Date(2026, 5, 10, 0, 5)), { from: "2026-06-03" });
});

test("between_two_dates_sends_both_days_as_chosen_for_the_date_asked", () => {
  const range = { date: "range", from: "2024-03-01", to: "2024-03-31" } as const;
  assert.deepEqual(ask(range), { query: "", after: "2024-03-01", before: "2024-03-31" });
  assert.deepEqual(ask({ ...range, field: "added" }), { query: "", added_after: "2024-03-01", added_before: "2024-03-31" });
  assert.deepEqual(ask({ date: "range", to: "2024-03-31" }), { query: "", before: "2024-03-31" });
  assert.deepEqual(ask({ date: "week", field: "added" }), { query: "", added_after: "2026-12-21" });
  // Las fechas escritas antes de elegir otra cosa no cuentan.
  assert.deepEqual(ask({ date: "year", from: "2020-01-01", to: "2020-02-01" }), { query: "", after: "2026-01-01" });
});

test("dates_the_backend_would_refuse_are_said_here", () => {
  assert.equal(problem(filters({ date: "range" })), "Elige al menos una de las dos fechas.");
  assert.equal(problem(filters({ date: "range", from: "2024-04-01", to: "2024-03-01" })), "«Desde» es posterior a «Hasta».");
  assert.equal(problem(filters({ date: "range", from: "0002-01-01" })), "Elige fechas a partir de 1970.");
  assert.equal(problem(filters({ date: "range", to: "20244-01-01" })), "Elige fechas a partir de 1970.");
  assert.equal(problem(filters({ date: "range", from: "2024-03-01", to: "2024-03-01" })), null);
  assert.equal(problem(filters({ date: "range", from: "2024-03-01" })), null);
  assert.equal(problem(filters({ from: "2024-04-01", to: "2024-03-01" })), null);
});

test("biggest_and_newest_go_first", () => {
  assert.deepEqual(ask({ order: "size" }, "lis"), { query: "lis", sort: "size", reverse: true });
  assert.deepEqual(ask({ order: "added" }, "lis"), { query: "lis", sort: "added", reverse: true });
  assert.deepEqual(ask({ order: "name" }, "lis"), { query: "lis", sort: "name", reverse: false });
});

test("the_pills_say_what_is_set_and_the_order_is_not_counted", () => {
  const all = filters({ size: "1G", date: "month", field: "added", pattern: "IMG_*.heic", order: "size" });
  assert.deepEqual(
    pills(all).map((pill) => pill.label),
    ["Más de 1 GB", "Añadido: último mes", "Nombre: IMG_*.heic", "Orden: tamaño"],
  );
  assert.equal(active(all), 3);
  assert.equal(active(filters({ order: "date" })), 0);
  assert.equal(active(filters({ date: "range", pattern: "  " })), 0);
});

test("the_pill_of_two_dates_reads_like_a_date", () => {
  const label = (more: Partial<Filters>) => pills(filters({ date: "range", ...more }))[0].label;
  assert.equal(label({ from: "2024-03-01", to: "2024-03-31" }), "1 mar 2024 – 31 mar 2024");
  assert.equal(label({ from: "2024-03-01", to: "2024-03-01" }), "1 mar 2024");
  assert.equal(label({ from: "2024-03-01" }), "Desde 1 mar 2024");
  assert.equal(label({ to: "2024-03-31", field: "added" }), "Añadido: hasta 31 mar 2024");
});

test("removing_one_pill_leaves_the_others", () => {
  const all = filters({ size: "1G", date: "range", field: "added", from: "2024-03-01", pattern: "a*" });
  assert.deepEqual(without(all, "date"), filters({ size: "1G", pattern: "a*" }));
  assert.deepEqual(without(all, "size"), { ...all, size: "" });
});

test("folders_are_not_asked_by_size_or_date", () => {
  assert.equal(foldersWithFileFilters("folder", filters({ size: "10M" })), true);
  assert.equal(foldersWithFileFilters("folder", filters({ date: "week" })), true);
  assert.equal(foldersWithFileFilters("folder", filters({ pattern: "a*", order: "name" })), false);
  assert.equal(foldersWithFileFilters("video", filters({ size: "10M" })), false);
});
