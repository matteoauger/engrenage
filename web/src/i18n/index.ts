import i18next from 'i18next'
import { initReactI18next } from 'react-i18next'

import de from './locales/de.json'
import en from './locales/en.json'
import es from './locales/es.json'
import fr from './locales/fr.json'
import it from './locales/it.json'
import nl from './locales/nl.json'

/** Languages offered in the UI switcher, in display order. Labels are the
 *  native names and are deliberately never translated. */
export const LANGUAGES = [
    { code: 'en', label: 'English' },
    { code: 'es', label: 'Español' },
    { code: 'de', label: 'Deutsch' },
    { code: 'fr', label: 'Français' },
    { code: 'it', label: 'Italiano' },
    { code: 'nl', label: 'Nederlands' },
] as const

export type LanguageCode = (typeof LANGUAGES)[number]['code']

const STORAGE_KEY = 'engrenage.lang'

function isSupported(code: string | null): code is LanguageCode {
    return !!code && LANGUAGES.some((language) => language.code === code)
}

/** Stored preference → browser language → English. Only fully supported
 *  language codes are accepted; a `pt-BR` browser locale falls back to
 *  `en` rather than to a partially supported language. */
function resolveLanguage(): LanguageCode {
    try {
        const stored = localStorage.getItem(STORAGE_KEY)
        if (isSupported(stored)) return stored
    } catch {
        // localStorage unavailable (privacy mode…) — fall through to detection.
    }
    const browser = navigator.language?.slice(0, 2).toLowerCase()
    return isSupported(browser) ? browser : 'en'
}

/** Switch the app language and remember the choice. Storage failures are
 *  non-fatal: the language still applies for the session. */
export function setLanguage(code: LanguageCode): void {
    void i18next.changeLanguage(code)
    try {
        localStorage.setItem(STORAGE_KEY, code)
    } catch {
        // Persistence is best-effort.
    }
}

// Resources are inlined, so init completes synchronously: `t()` is safe
// everywhere from the first render, including the root error page.
i18next.use(initReactI18next).init({
    lng: resolveLanguage(),
    fallbackLng: 'en',
    resources: {
        en: { translation: en },
        es: { translation: es },
        de: { translation: de },
        fr: { translation: fr },
        it: { translation: it },
        nl: { translation: nl },
    },
    // React already escapes rendered values; i18next escaping would
    // double-escape and show HTML entities in the UI.
    interpolation: { escapeValue: false },
    // An empty translation must fall back to `en`, not render as "".
    returnEmptyString: false,
})

// Keep <html lang> in step with the active language for screen readers and
// OS spell-check: subscribing to the event covers init, setLanguage and any
// future changeLanguage caller.
document.documentElement.lang = i18next.language
i18next.on('languageChanged', (lng) => {
    document.documentElement.lang = lng
})

export default i18next
