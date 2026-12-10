import { describe, expect, it } from "vitest";
import en from "./en.json";
import vi from "./vi.json";

/** Flatten nested JSON to dot-path -> string leaf. */
function flatten(o: Record<string, unknown>, prefix = ""): Record<string, string> {
  return Object.entries(o).reduce<Record<string, string>>((acc, [k, v]) => {
    const key = prefix ? `${prefix}.${k}` : k;
    if (typeof v === "string") acc[key] = v;
    else Object.assign(acc, flatten(v as Record<string, unknown>, key));
    return acc;
  }, {});
}

const placeholders = (s: string) => (s.match(/{{\w+}}/g) ?? []).sort().join(",");

describe("i18n EN/VI parity", () => {
  const e = flatten(en);
  const v = flatten(vi);

  it("has identical key sets", () => {
    expect(Object.keys(v).sort()).toEqual(Object.keys(e).sort());
  });
  it("has no empty values", () => {
    for (const [k, val] of [...Object.entries(e), ...Object.entries(v)]) {
      expect(val.trim(), k).not.toBe("");
    }
  });
  it("keeps the same interpolation placeholders", () => {
    for (const k of Object.keys(e)) expect(placeholders(v[k]!), k).toBe(placeholders(e[k]!));
  });
});
