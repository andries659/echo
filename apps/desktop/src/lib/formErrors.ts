import { IpcError } from "./ipc";

export type FieldErrors = Record<string, string>;

/**
 * Split an error into a field error (shown under the input) or a form-level
 * message. `aliases` maps server codes or field names onto this form's
 * fields; anything unmapped becomes the form message, never silently dropped.
 */
export function splitError(
  e: unknown,
  fields: readonly string[],
  aliases: Record<string, string> = {},
): { fields: FieldErrors; form: string | null } {
  const message = e instanceof Error ? e.message : String(e);
  if (e instanceof IpcError) {
    const target = aliases[e.code] ?? (e.field ? (aliases[e.field] ?? e.field) : undefined);
    if (target && fields.includes(target)) return { fields: { [target]: message }, form: null };
  }
  return { fields: {}, form: message };
}
