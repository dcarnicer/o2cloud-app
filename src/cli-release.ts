/** What Settings says of the CLI's newest release. */

/** The part of `check_cli_update`'s answer the text needs. */
export interface CliReleaseFound {
  current: string;
  latest: string | null;
  update_available: boolean;
  /** Where this system's file is; null if the release doesn't have it under
   * the name the app knows. */
  asset_url: string | null;
}

/** Whether Settings can install it: newer, and with this system's file. */
export function installable(release: CliReleaseFound): boolean {
  return release.update_available && Boolean(release.latest) && Boolean(release.asset_url);
}

/** The line under «Actualizar CLI». A newer release without this system's
 * file isn't «al día»: it can't be installed from here, and comes with the
 * app. */
export function cliReleaseText(release: CliReleaseFound): string {
  if (!release.latest) return "No se pudo determinar la última versión.";
  if (installable(release)) return `Hay una versión nueva: ${release.latest} (actual: ${release.current}).`;
  if (release.update_available) {
    return (
      `Hay una versión nueva, la ${release.latest} (actual: ${release.current}), pero no se puede instalar ` +
      "desde aquí: no trae el archivo para este sistema que espera la app. Llegará con una versión nueva de Cúmulo."
    );
  }
  return `Estás al día (${release.current}). Última publicada: ${release.latest}.`;
}
