// The name a download is saved under, apart from the page so it can be
// tested (`npm run test:web`).

/** The name to save the remote file `name` under: one file name, whatever
 * the remote one holds. On every system a path separator in it is replaced
 * (as are `.` and `..`), so a name joined to the chosen folder stays in it;
 * O2 also allows characters and device names that Windows cannot save. The
 * backend does the same to what it is given (`download_file_name` in
 * transfer.rs) and refuses a download into a folder whose name isn't whole
 * in its path. */
export function safeDownloadName(name: string, windows: boolean): string {
  if (!windows) {
    const safe = name.replace(/[/\u0000]/g, "_");
    return !safe || safe === "." || safe === ".." ? "_" : safe;
  }
  const reserved = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;
  let safe = name
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
    .replace(/[. ]+$/g, "");
  if (!safe || safe === "." || safe === "..") safe = "_";
  if (reserved.test(safe)) safe = `_${safe}`;
  if (safe.length > 180) {
    const dot = safe.lastIndexOf(".");
    const extension = dot > 0 && safe.length - dot <= 32 ? safe.slice(dot) : "";
    safe = safe.slice(0, 180 - extension.length) + extension;
    safe = safe.replace(/[. ]+$/g, "");
    if (!safe) safe = "_";
  }
  return safe;
}
