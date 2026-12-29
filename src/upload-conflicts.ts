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
  cloud: { size: number; modified?: string | null };
}

/** What one box of the question stands for. */
export interface ConflictGroup extends UploadConflict {
  /** How many files. */
  count: number;
}

const newest = (a?: string | null, b?: string | null) => (!a || (b && Date.parse(b) > Date.parse(a)) ? b : a);

/** Where uploading it again takes it: its own folder, or else the job's.
 * Null for a file inside an uploaded folder whose subfolder isn't known (a
 * question saved by 1.6.2): in the job's folder it could replace another. */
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

/** The question. `where`: the folder of the cloud; `service`: its short name. */
export function conflictQuestion(groups: ConflictGroup[], where: string, service: string): string {
  const files = groups.reduce((sum, group) => sum + group.count, 0);
  if (groups.length === 1 && files === 1) {
    return `«${groups[0].name}» ya está en ${where} con otro tamaño. Ignóralo o sobrescríbelo (la versión de ${service} irá a la papelera).`;
  }
  if (groups.length === 1) {
    const folder = groups[0].local.split(/[\\/]/).filter(Boolean).pop() || groups[0].local;
    return `${files.toLocaleString("es-ES")} de los .zip de «${folder}» ya están en ${where} con otro tamaño. Ignóralos o sobrescríbelos (las versiones de ${service} irán a la papelera).`;
  }
  return `${plural(files, "archivo", "archivos")} ya están en ${where} con otro tamaño. Ignóralos, sobrescríbelos todos (las versiones de ${service} irán a la papelera) o marca solo los que quieras sobrescribir.`;
}
