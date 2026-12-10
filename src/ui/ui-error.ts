import type { AppError } from "./tauri-contract-types";

/** Anything shown in the error banner: a Rust `AppError` or an unexpected JS failure. */
export type UiError = AppError | { kind: "unknown"; message: string };

const isObj = (e: unknown): e is Record<string, unknown> => typeof e === "object" && e !== null;
const msg = (e: Record<string, unknown>) => String(e.message ?? "");

/** Normalise anything thrown by a Tauri command into a `UiError`. */
export function toUiError(e: unknown): UiError {
  if (isObj(e) && typeof e.kind === "string") {
    switch (e.kind) {
      case "rate_limited":
        return { kind: "rate_limited", retryAfterSecs: Number(e.retryAfterSecs) || 0 };
      case "network":
      case "io":
      case "parse":
      case "pob":
      case "busy":
        return { kind: e.kind, message: msg(e) };
      case "upstream":
        return { kind: "upstream", status: Number(e.status) || 0, message: msg(e) };
      case "llm":
        return { kind: "llm", reason: String(e.reason ?? "unknown"), message: msg(e) };
      case "cancelled":
        return { kind: "cancelled" };
    }
  }
  return { kind: "unknown", message: e instanceof Error ? e.message : String(e) };
}

/** i18n key for the friendly part of an error (details stay English, shown muted). */
export function errorKey(e: UiError): string {
  if (e.kind === "upstream") return e.status === 400 ? "error.badQuery" : "error.upstream";
  if (e.kind === "llm") return `error.llm.${e.reason}`;
  return `error.${e.kind}`;
}
