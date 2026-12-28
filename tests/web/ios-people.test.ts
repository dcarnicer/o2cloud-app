import assert from "node:assert/strict";
import { test } from "node:test";

import type { VirtualEntry } from "../../src-ios/files.ts";
import {
  applyChange,
  cleanName,
  mergePlan,
  mergeText,
  mergedText,
  otherPeople,
  peopleNamed,
  personName,
  personNameProblem,
  personSpeech,
  reloadToCheck,
  renamedText,
} from "../../src-ios/people.ts";

/** Sin `name`, como la da O2: su ID por nombre. */
function person(id: number, files: number, name = String(id)): VirtualEntry {
  return { key: `label:${id}`, name, files, size: 0, kind: "label-people" };
}

const ana = person(1, 10, "Ana");
const luis = person(2, 3, "Luis");
const nameless = person(770001, 40);
const another = person(770002, 1);

test("a_person_without_a_name_never_shows_its_id", () => {
  assert.equal(personName(nameless), "Sin nombre");
  assert.equal(personSpeech(nameless), "Sin nombre, 40 fotos");
  assert.equal(personSpeech(another), "Sin nombre, 1 foto");
  const said = [mergeText(mergePlan(nameless, another)), mergedText(nameless, another)];
  assert.doesNotMatch(JSON.stringify(said), /77000/);
});

test("the_person_with_a_name_stays_and_of_two_names_the_chosen_one", () => {
  assert.equal(mergePlan(ana, nameless).into, ana);
  assert.equal(mergePlan(nameless, ana).into, ana);
  assert.equal(mergePlan(ana, luis).into, luis);
  assert.equal(mergePlan(luis, ana).from, luis);
  assert.equal(mergePlan(nameless, another).into, another);
});

test("before_merging_it_says_which_name_is_lost_and_that_there_is_no_way_back", () => {
  assert.deepEqual(mergeText(mergePlan(ana, luis)), {
    result: "Quedará una sola persona, «Luis», con 13 fotos.",
    lost: "El nombre «Ana» se pierde.",
    final: "O2 no permite deshacerlo.",
  });
  assert.equal(mergeText(mergePlan(ana, nameless)).lost, null);
  assert.equal(mergeText(mergePlan(nameless, ana)).lost, null);
  assert.equal(mergeText(mergePlan(ana, person(3, 1, "Ana"))).lost, null);
  assert.equal(mergeText(mergePlan(nameless, another)).result, "Quedará una sola persona, sin nombre, con 41 fotos.");
});

test("after_merging_it_says_who_they_are_now", () => {
  assert.equal(mergedText(ana, luis), "«Ana» y «Luis» ya son la misma persona");
  assert.equal(mergedText(nameless, ana), "Ya son la misma persona: «Ana»");
  assert.equal(mergedText(nameless, another), "Las dos ya son la misma persona");
});

test("a_name_is_cleaned_and_holds_a_hundred_characters", () => {
  assert.equal(cleanName("  Ana   María \n"), "Ana María");
  assert.equal(personNameProblem(""), null);
  assert.equal(personNameProblem("😀".repeat(100)), null);
  assert.equal(personNameProblem("a".repeat(101)), "El nombre puede tener como mucho 100 caracteres.");
  assert.equal(renamedText("", "Ana"), "Ahora se llama «Ana»");
  assert.equal(renamedText("Ana", "Eva"), "«Ana» ahora se llama «Eva»");
  assert.equal(renamedText("Ana", ""), "«Ana» ya no tiene nombre");
});

test("the_others_come_with_the_named_first_and_then_by_their_photos", () => {
  const moment: VirtualEntry = { key: "label:9", name: "Verano", files: 99, size: 0, kind: "label-moments" };
  const others = otherPeople([nameless, luis, moment, another, ana, person(4, 5, "Íñigo")], "2");
  assert.deepEqual(others.map(personName), ["Ana", "Íñigo", "Sin nombre", "Sin nombre"]);
  assert.deepEqual(peopleNamed(others, " inig").map(personName), ["Íñigo"]);
  assert.equal(peopleNamed(others, "sin nombre").length, 2);
  assert.equal(peopleNamed(others, "770001").length, 0);
});

test("a_failure_that_may_have_been_done_asks_to_read_the_people_again", () => {
  assert.ok(reloadToCheck("Puede que se haya hecho: recarga para comprobarlo.\nHTTP request failed: timed out"));
  assert.ok(reloadToCheck("Una de las dos personas ya no está: puede que ya se hayan fusionado. Recarga para comprobarlo."));
  assert.ok(reloadToCheck("Esa persona ya no está. Recarga la vista y vuelve a intentarlo.\nNot found"));
  assert.ok(!reloadToCheck("HTTP request failed: timed out"));
});

test("a_change_shows_at_once_without_asking_o2", () => {
  const all = [ana, luis, nameless];
  assert.equal(applyChange(all, { renamed: { key: nameless.key, name: "Eva" } })[2].name, "Eva");
  assert.equal(personName(applyChange(all, { renamed: { key: ana.key, name: "" } })[0]), "Sin nombre");
  const merged = applyChange(all, { merged: { from: ana.key, into: luis.key, files: ana.files } });
  assert.deepEqual(merged.map((one) => [one.key, one.files]), [[luis.key, 13], [nameless.key, 40]]);
  assert.deepEqual(applyChange(all, { listed: [luis] }), [luis]);
});
