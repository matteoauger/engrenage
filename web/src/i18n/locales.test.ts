import { describe, expect, it } from 'vitest'

import de from './locales/de.json'
import en from './locales/en.json'
import es from './locales/es.json'
import fr from './locales/fr.json'
import itLocale from './locales/it.json'
import nl from './locales/nl.json'

type Locale = Record<string, unknown>

// `en` is the reference: i18next falls back to it, but a missing key in
// another locale still shows English text to that language's users. This
// guard keeps the locales structurally in sync — adding a key to en.json
// without translating it fails here immediately.

/** Every leaf path of a locale file, as dot-joined keys. */
function flattenKeys(locale: Locale, prefix = ''): string[] {
    return Object.entries(locale).flatMap(([key, value]) => {
        const path = prefix ? `${prefix}.${key}` : key
        if (value !== null && typeof value === 'object') {
            return flattenKeys(value as Locale, path)
        }
        return [path]
    })
}

const REFERENCE = flattenKeys(en).sort()

const LOCALES: Record<string, Locale> = { de, es, fr, it: itLocale, nl }

describe('locale completeness', () => {
    it('the reference locale has no duplicate leaf keys', () => {
        // A duplicate JSON key silently overwrites in JS; the sort-unique
        // comparison would hide it, so check explicitly.
        const keys = flattenKeys(en)
        expect(new Set(keys).size).toBe(keys.length)
    })

    for (const [code, locale] of Object.entries(LOCALES)) {
        it(`${code}.json mirrors en.json's key structure exactly`, () => {
            expect(flattenKeys(locale).sort()).toEqual(REFERENCE)
        })

        it(`${code}.json translates representative Mods text and preserves placeholders`, () => {
            const englishMods = en.mods as Locale
            const translatedMods = locale.mods as Locale
            const representativeKeys = [
                'subtitle',
                'add',
                'operationErrors.unknown',
            ]

            for (const key of representativeKeys) {
                const english = getPath(englishMods, key)
                const translated = getPath(translatedMods, key)

                expect(translated, `${code}: mods.${key}`).not.toBe(english)
                expect(
                    placeholders(translated),
                    `${code}: mods.${key}`
                ).toEqual(placeholders(english))
            }
        })
    }
})

function getPath(value: Locale, path: string): string {
    const result = path.split('.').reduce<unknown>((current, key) => {
        if (current === null || typeof current !== 'object') return undefined
        return (current as Locale)[key]
    }, value)
    if (typeof result !== 'string') {
        throw new Error(`Expected locale string at ${path}`)
    }
    return result
}

function placeholders(value: string): string[] {
    return [...value.matchAll(/{{\s*([^}]+?)\s*}}/g)]
        .map((match) => match[1])
        .sort()
}
