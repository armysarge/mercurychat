// What kind of build this is, as the shell reports it (diag.ts AppInfo).
// Diagnostics is on the rail for development builds and pre-releases (a
// beta), not for a release out of beta (owner, 1 Dec). No Vue here: tested
// on its own.

/** The shell's facts this needs. */
export type BuildFacts = { app_version: string; simulator: boolean };

/** A semver pre-release (`1.0.0-beta.1`, `-rc.2`); build metadata (`+…`) is not one. */
export function isPreRelease(version: string): boolean {
  return version.split("+")[0].includes("-");
}

/** Diagnostics is offered: a development build or a pre-release. Not before
 *  the shell has said which, so a release never shows it for a moment. */
export function showDiagnostics(facts: BuildFacts | null): boolean {
  return !!facts && (facts.simulator || isPreRelease(facts.app_version));
}
