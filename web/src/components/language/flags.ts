import type { LanguageCode } from '../../i18n'

// Official ISO-3166 flag SVGs from the `flag-icons` package. Each import is
// inlined by Vite as a bundled asset URL, so only these six files ship.
import deFlag from 'flag-icons/flags/4x3/de.svg'
import enFlag from 'flag-icons/flags/4x3/gb.svg'
import esFlag from 'flag-icons/flags/4x3/es.svg'
import frFlag from 'flag-icons/flags/4x3/fr.svg'
import itFlag from 'flag-icons/flags/4x3/it.svg'
import nlFlag from 'flag-icons/flags/4x3/nl.svg'

export const FLAGS: Record<LanguageCode, string> = {
    en: enFlag,
    es: esFlag,
    de: deFlag,
    fr: frFlag,
    it: itFlag,
    nl: nlFlag,
}
