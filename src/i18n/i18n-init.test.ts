import { describe, expect, it } from "vitest";
import { initI18n } from "./i18n-init";

describe("i18n-init", () => {
  it("defaults to en and switches to vi", () => {
    const i = initI18n();
    expect(i.t("app.ready")).toBe("Ready");
    initI18n("vi");
    expect(i.t("app.ready")).toBe("Sẵn sàng");
    initI18n("en");
  });
});
