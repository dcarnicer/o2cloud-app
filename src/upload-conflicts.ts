// What is asked about the files the service has in another version (main.ts's
// `askUploadConflicts`), apart from the page so it can be tested (`npm run
// test:web`).
import { plural } from "./counts.ts";

/** A file the CLI didn't upload because O2 has one of another size (exit 5). */
export interface UploadConflict {
  local: string;
  /** The folder of the cloud it was going to, for a file inside an uploaded
   * folder; without them, the job's. */
  folder_id?: number | null;
  folder_path?: string | null;
  /** A folder that went as a .zip: uploading it again zips it again. */
  zip?: boolean;
  name: string;
  size: number;
  modified?: string | null;
  /** `ids`: several for a file in parts (`parts`, in a queue saved by 0.5.x). */
  cloud: { size: number; modified?: string | null; ids?: number[]; parts?: number[] };
}

/** What one box of the question stands for. */
export interface ConflictGroup extends UploadConflict {
  /** How many files. */
  count: number;
}

const newest = (a?: string | null, b?: string | null) => (!a || (b && Date.parse(b) > Date.parse(a)) ? b : a);

/** Where uploading it again takes it: its own folder, or else the job's.
 * Null for a file inside an uploaded folder whose subfolder isn't known (a
 * question saved by 1.7.0): in the job's folder it could replace another. */
export function conflictFolder(
  conflict: UploadConflict,
  job: { path: string; folder_id: number | null; folder_path: string },
): { folder_id: number | null; folder_path: string } | null {
  if (conflict.folder_path) return { folder_id: conflict.folder_id ?? null, folder_path: conflict.folder_path };
  if (!conflict.zip && conflict.local !== job.path) return null;
  return { folder_id: job.folder_id, folder_path: job.folder_path };
}

/** The conflicts to ask about, each with its box: a file's its own, and one
 * for all the zips of a folder (a large one goes in several), which are
 * uploaded again together. */
export function groupConflicts(conflicts: UploadConflict[]): ConflictGroup[] {
  const groups: ConflictGroup[] = [];
  const names = new Map<ConflictGroup, string[]>();
  for (const conflict of conflicts) {
    const same = conflict.zip && groups.find((group) => group.zip && group.local === conflict.local);
    if (!same) {
      const group = { ...conflict, cloud: { ...conflict.cloud }, count: 1 };
      groups.push(group);
      names.set(group, [conflict.name]);
      continue;
    }
    same.count++;
    same.size += conflict.size;
    same.modified = newest(same.modified, conflict.modified);
    same.cloud.size += conflict.cloud.size;
    same.cloud.modified = newest(same.cloud.modified, conflict.cloud.modified);
    names.get(same)!.push(conflict.name);
  }
  for (const [group, all] of names) {
    // «A, B y C», or «A, B y 7 más».
    const shown = all.length > 3 ? [...all.slice(0, 2), `${(all.length - 2).toLocaleString("es-ES")} más`] : all;
    group.name = shown.length > 1 ? `${shown.slice(0, -1).join(", ")} y ${shown[shown.length - 1]}` : shown[0];
  }
  return groups;
}

/** The CLI's limit for a file sent whole (transfer.rs `CLI_MAX_WHOLE_SIZE`). */
const MAX_WHOLE = 4096 * 1024 * 1024;

/** Whether «Conservar las dos» is for it: a file sent whole, next to one that
 * is whole too. Not a folder's .zip, nor a file in parts, whose parts would
 * get mixed up with the other version's (the backend refuses them as well). */
export function canKeepBoth({ zip, size, cloud }: UploadConflict): boolean {
  return !zip && size <= MAX_WHOLE && (cloud.ids?.length ?? 0) <= 1 && (cloud.parts?.length ?? 0) <= 1;
}

/** The question. `where`: the folder of the cloud; `service`: its short name. */
export function conflictQuestion(groups: ConflictGroup[], where: string, service: string): string {
  const files = groups.reduce((sum, group) => sum + group.count, 0);
  const rest = groups.filter((group) => !canKeepBoth(group));
  const some = rest.length < groups.length;
  if (groups.length === 1) {
    const [group] = groups;
    if (files === 1 && some) {
      return `«${group.name}» ya está en ${where} con otro tamaño. «Ignorar» no sube nada, «Sobrescribir» manda la versión de ${service} a la papelera y «Conservar las dos» sube la tuya como «nombre (1)» sin tocar la de ${service}.`;
    }
    if (files === 1) {
      const why = group.zip ? "es el .zip de una carpeta" : "va en partes";
      return `«${group.name}» ya está en ${where} con otro tamaño. Ignóralo o sobrescríbelo (la versión de ${service} irá a la papelera). No se pueden conservar las dos porque ${why}.`;
    }
    const folder = group.local.split(/[\\/]/).filter(Boolean).pop() || group.local;
    return `${files.toLocaleString("es-ES")} de los .zip de «${folder}» ya están en ${where} con otro tamaño. Ignóralos o sobrescríbelos (las versiones de ${service} irán a la papelera). De un .zip no se pueden conservar las dos.`;
  }
  const start = `${plural(files, "archivo", "archivos")} ya están en ${where} con otro tamaño.`;
  const marks = "Marca algunos para aplicarlo solo a ellos; el resto se ignora.";
  if (!some) {
    return `${start} «Ignorar» no sube nada y «Sobrescribir» manda las versiones de ${service} a la papelera. No se pueden conservar las dos porque van en partes o en .zip. ${marks}`;
  }
  const keep = `${start} «Ignorar» no sube nada, «Sobrescribir» manda las versiones de ${service} a la papelera y «Conservar las dos» sube los tuyos como «nombre (1)» sin tocar los de ${service}.`;
  if (!rest.length) return `${keep} ${marks}`;
  const except =
    rest.length === 1
      ? `De «${rest[0].name}» no se pueden conservar las dos (va en partes o en .zip): ese botón no lo sube.`
      : `De ${rest.length.toLocaleString("es-ES")} no se pueden conservar las dos (van en partes o en .zip): ese botón no los sube.`;
  return `${keep} ${except} ${marks}`;
}

export type ConflictAction = "overwrite" | "keep";

/** What `action` uploads: of those ticked (none ticked: of all), for «keep»
 * only those it is for. The rest are ignored. */
export function conflictChoice(groups: ConflictGroup[], ticked: boolean[], action: ConflictAction): ConflictGroup[] {
  const any = ticked.includes(true);
  return groups.filter((group, at) => (!any || ticked[at]) && (action === "overwrite" || canKeepBoth(group)));
}

/** The buttons' texts, which say how many each is for. `keep` is null when
 * none of the files can be kept, and disabled when none of those ticked. */
export function conflictButtons(groups: ConflictGroup[], ticked: boolean[]) {
  const all = groups.length;
  const marked = ticked.filter(Boolean).length;
  const kept = conflictChoice(groups, ticked, "keep").length;
  const count = (n: number) => n.toLocaleString("es-ES");
  const single = all === 1;
  const which = single ? "" : !marked ? ` los ${count(all)}` : marked === 1 ? " el marcado" : ` los ${count(marked)} marcados`;
  const target = marked || all;
  let keep = "Conservar las dos";
  if (!single && kept) {
    const of = !marked ? `los ${count(all)}` : marked === 1 ? "el marcado" : `los ${count(marked)} marcados`;
    keep += kept < target ? ` de ${count(kept)} de ${of}` : marked === 1 ? " del marcado" : ` de ${of}`;
  }
  return {
    overwrite: `Sobrescribir${which}`,
    keep: groups.some(canKeepBoth) ? { label: keep, disabled: !kept } : null,
    ignore: single ? "Ignorar" : `Ignorar los ${count(all)}`,
  };
}
