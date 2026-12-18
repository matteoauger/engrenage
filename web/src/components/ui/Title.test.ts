import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { Title } from './Title'

describe('Title', () => {
    it.each([
        ['h1', 'h1'],
        ['h2', 'h2'],
        ['h3', 'h3'],
        ['h4', 'h4'],
        ['h5', 'h5'],
        ['h6', 'h6'],
    ] as const)('renders level %s as a semantic <%s>', (level, tag) => {
        const markup = renderToStaticMarkup(
            createElement(Title, { level, children: 'Heading' })
        )

        expect(markup).toContain(`<${tag}`)
        expect(markup).toContain('>Heading</')
    })

    it('renders the sub level as supporting paragraph text', () => {
        const markup = renderToStaticMarkup(
            createElement(Title, {
                level: 'sub',
                children: 'Supporting text',
            })
        )

        expect(markup).toContain('<p')
        expect(markup).toContain('>Supporting text</p>')
        expect(markup).toContain('text-text-muted')
    })

    it('allows a className override while retaining level defaults', () => {
        const markup = renderToStaticMarkup(
            createElement(Title, {
                level: 'h1',
                className: 'text-xl text-danger',
                children: 'Heading',
            })
        )

        expect(markup).toContain('text-xl')
        expect(markup).toContain('text-danger')
        expect(markup).not.toContain('text-2xl')
    })
})
