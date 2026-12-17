// El login de app del CLI (la sesión que se renueva sola sin SMS): la
// validación de los campos que escribe el usuario, lo que se manda al
// backend y la redacción del secret en los mensajes (`npm run test:web`).

export type LoginMethod = "web" | "app";

export interface AppCredentials {
  clientId: string;
  clientSecret: string;
}

export type CredentialsCheck =
  | { ok: true; credentials: AppCredentials }
  | { ok: false; error: string; missing: "id" | "secret" | null };

export const MISSING_APP_CREDENTIALS =
  "Escribe el client id y el client secret del login de app.";
export const INVALID_APP_CREDENTIALS =
  "El client id o el client secret tienen caracteres que no se pueden usar.";

/** Comprueba el client id y el secret escritos: los dos, sin espacios
 * alrededor y sin caracteres de control. Los mensajes nunca repiten lo
 * escrito. */
export function checkAppCredentials(clientId: string, clientSecret: string): CredentialsCheck {
  const id = clientId.trim();
  const secret = clientSecret.trim();
  if (!id || !secret) {
    return {
      ok: false,
      error: MISSING_APP_CREDENTIALS,
      missing: !id ? "id" : "secret",
    };
  }
  const control = /[\u0000-\u001f\u007f-\u009f]/;
  if (control.test(id) || control.test(secret)) {
    return { ok: false, error: INVALID_APP_CREDENTIALS, missing: null };
  }
  return { ok: true, credentials: { clientId: id, clientSecret: secret } };
}

/** El secret nunca aparece en un mensaje: el backend ya lo redacta, y la
 * ventana lo vuelve a quitar por si acaso. */
export function redactSecret(message: string, secret: string | null | undefined): string {
  if (!secret) return message;
  return message.split(secret).join("<redacted>");
}

/** Lo que se pasa a `invoke("login", …)`: el login web no manda
 * credenciales; el de app las manda con `method: "app"`. */
export function loginRequest(
  method: LoginMethod,
  service: string,
  resumeQueue: boolean,
  credentials?: AppCredentials,
): {
  service: string;
  method: LoginMethod;
  resumeQueue: boolean;
  clientId?: string;
  clientSecret?: string;
} {
  if (method === "app") {
    if (!credentials) throw new Error(MISSING_APP_CREDENTIALS);
    return {
      service,
      method,
      resumeQueue,
      clientId: credentials.clientId,
      clientSecret: credentials.clientSecret,
    };
  }
  return { service, method: "web", resumeQueue };
}
