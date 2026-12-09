// How the window takes what the backend says of the session: an ended one
// asks for a login, anything else is an error to show.

/** Whether `message` says the session has ended: the backend's
 * `SESSION_EXPIRED` (cli.rs), which it gives for any run the CLI refused
 * for the session, or the CLI's own words for one. */
export function isSessionError(message: string): boolean {
  return /sesión de O2 ha caducado|Session expired|Authentication failed|Not logged in/i.test(message);
}

/** What a `get_session_status` that failed means for the window. Since
 * CLI 2.3.2 `status` says "not logged in" only when there is no session;
 * trouble reading the one there is (its file damaged, the keychain locked
 * or refusing) is an error, as is a CLI that couldn't run. Only an ended
 * session is a logout, with the login window; anything else is said,
 * without it, and the session the window knew of stays (the queue isn't
 * stopped for it either: the backend stops it for an ended session
 * only). */
export function statusFailure(message: string): "logged_out" | "error" {
  return isSessionError(message) ? "logged_out" : "error";
}

/** The errors of `status` said so far: each said once while it lasts, not
 * again for every folder opened meanwhile (each `ls` signed out asks
 * `status` again). `fresh(message)` is whether to say it; `answered()`, a
 * `status` that answered, forgets it, so the next one is said again. */
export function statusErrors() {
  let said = "";
  return {
    fresh(message: string): boolean {
      const fresh = message !== said;
      said = message;
      return fresh;
    },
    answered() {
      said = "";
    },
  };
}
