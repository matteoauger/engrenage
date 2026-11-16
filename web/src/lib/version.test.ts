import { describe, expect, it } from 'vitest'

import {
    compareGameVersions,
    compareVersionNames,
    parseGameVersion,
} from './version'

function v(name: string) {
    const parsed = parseGameVersion(name)
    if (!parsed) throw new Error(`expected ${name} to parse`)
    return parsed
}

describe('parseGameVersion', () => {
    it('parses upstream shapes', () => {
        expect(v('1.22.7')).toEqual({
            major: 1,
            minor: 22,
            patch: 7,
            pre: [],
        })
        expect(v('1.22.0-rc.10')).toEqual({
            major: 1,
            minor: 22,
            patch: 0,
            pre: ['rc', 10],
        })
        expect(v('1.22.0-pre.1').pre).toEqual(['pre', 1])
        expect(v('1.4.5-dev.3').pre).toEqual(['dev', 3])
        // Multi-identifier pre-releases parse (semver allows them).
        expect(v('1.22.0-rc.1.beta.2').pre).toEqual(['rc', 1, 'beta', 2])
    })

    it('rejects non-versions', () => {
        for (const name of [
            '',
            '   ',
            '1.22',
            'v1.22.7',
            'latest',
            '1.22.7+build',
            // Non-zero major, small minor/patch: the upstream constraint.
            '0.22.0',
            '1.100.0',
            '1.22.100',
            // Leading zeros are invalid semver for core components too.
            '01.22.0',
            '1.22.0-',
            '1.22.0-rc.',
            '1.22.0-rc.01',
        ]) {
            expect(parseGameVersion(name), name).toBeNull()
        }
    })

    it('compares a name equal to itself (canonical round trip)', () => {
        for (const name of [
            '1.22.7',
            '1.22.0-rc.10',
            '1.22.0-pre.1',
            '1.4.5-dev.3',
            '1.22.0-rc.1.beta.2',
        ]) {
            expect(compareGameVersions(v(name), v(name)), name).toBe(0)
        }
    })
})

describe('compareGameVersions', () => {
    it('orders pre-releases before their release', () => {
        expect(
            compareGameVersions(v('1.22.0-rc.10'), v('1.22.0'))
        ).toBeLessThan(0)
        expect(
            compareGameVersions(v('1.22.0'), v('1.22.0-rc.10'))
        ).toBeGreaterThan(0)
    })

    it('orders numeric pre-release identifiers numerically', () => {
        expect(
            compareGameVersions(v('1.22.0-rc.2'), v('1.22.0-rc.10'))
        ).toBeLessThan(0)
        expect(
            compareGameVersions(v('1.22.0-pre.2'), v('1.22.0-pre.10'))
        ).toBeLessThan(0)
    })

    it('orders core versions', () => {
        expect(compareGameVersions(v('1.22.0'), v('1.22.1'))).toBeLessThan(0)
        expect(compareGameVersions(v('1.21.9'), v('1.22.0'))).toBeLessThan(0)
        expect(compareGameVersions(v('1.22.7'), v('1.22.7'))).toBe(0)
    })

    it('treats a release as newer than any of its pre-releases', () => {
        expect(
            compareGameVersions(v('1.22.0'), v('1.22.0-pre.99'))
        ).toBeGreaterThan(0)
    })

    it('orders identifier kinds like semver (numeric < alphanumeric)', () => {
        expect(
            compareGameVersions(v('1.0.0-1'), v('1.0.0-alpha'))
        ).toBeLessThan(0)
    })

    it('sorts a shorter pre-release list before a longer prefix of itself', () => {
        expect(
            compareGameVersions(v('1.0.0-alpha'), v('1.0.0-alpha.1'))
        ).toBeLessThan(0)
        expect(
            compareGameVersions(v('1.0.0-alpha.1'), v('1.0.0-alpha.beta'))
        ).toBeLessThan(0)
    })
})

describe('compareVersionNames', () => {
    it('compares raw names', () => {
        expect(compareVersionNames('1.22.0-rc.10', '1.22.0')).toBeLessThan(0)
        expect(compareVersionNames('1.22.7', '1.22.7')).toBe(0)
    })

    it('returns null instead of guessing on unparseable input', () => {
        expect(compareVersionNames('1.22.7', 'latest')).toBeNull()
        // Either side unparseable — including both.
        expect(compareVersionNames('latest', '1.22.7')).toBeNull()
        expect(compareVersionNames('latest', 'nope')).toBeNull()
    })
})
