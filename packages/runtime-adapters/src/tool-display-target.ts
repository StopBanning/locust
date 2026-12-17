// Only a description of the target may travel to the row. Never persist the
// arguments bag or use its fallback as a command, path authority or approval.
import { redactSecrets } from "./codex-events.js";

export function toolDisplayTarget(args: unknown, name?: string): string | undefined {
  if (args === null || typeof args !== "object" || Array.isArray(args)) return undefined;
  for (const [key, value] of Object.entries(args)) {
    const words = key.replace(/([A-Z])([A-Z][a-z])/g, "$1 $2").replace(/([a-z0-9])([A-Z])/g, "$1 $2").toLowerCase().split(/[^a-z0-9]+/);
    if (words.some(word => /^(?:apikey|authtoken|privatekey|clientsecret|instruction|snippet|replacement|newstring|oldstring|diff|prompt|body|bodies|content|text|input|output|message|description|patch|code|script|password|passphrase|secret|token|key|auth|authorization|credential|cookie|headers?|bearer)s?$/.test(word))) continue;
    if (typeof value !== "string" || /[\p{Cc}\u2028\u2029]/u.test(value)) continue;
    const trimmed = value.trim();
    if (trimmed.length === 0 || trimmed.toLowerCase() === name?.trim().toLowerCase() || trimmed.length > 200 || redactSecrets(trimmed) !== trimmed) continue;
    // Credentials in an address are not useful to the row.
    if (/\b[a-z][a-z\d+.-]*:\/\/[^\s/]+@/i.test(trimmed)) continue;
    return trimmed;
  }
  return undefined;
}
