import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import en from "./en.json";
import vi from "./vi.json";

export type AppLanguage = "en" | "vi";

/** Initialise i18n. `lng` comes from settings later (phase 07); default en. */
export function initI18n(lng: AppLanguage = "en") {
  if (!i18n.isInitialized) {
    void i18n.use(initReactI18next).init({
      resources: { en: { translation: en }, vi: { translation: vi } },
      lng,
      fallbackLng: "en",
      interpolation: { escapeValue: false },
    });
  } else {
    void i18n.changeLanguage(lng);
  }
  return i18n;
}
