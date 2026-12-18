import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { SelectField } from './SelectField'

describe('SelectField', () => {
    it('renders an accessible labeled select with its options', () => {
        const markup = renderToStaticMarkup(
            createElement(SelectField, {
                label: 'Mode',
                description: 'Choose an option.',
                value: 'advanced',
                onChange: () => {},
                options: [
                    { value: 'basic', label: 'Basic' },
                    { value: 'advanced', label: 'Advanced' },
                ],
            })
        )

        expect(markup).toContain('<label')
        expect(markup).toContain('for="')
        expect(markup).toContain('<select')
        expect(markup).toContain('value="advanced"')
        expect(markup).toContain('>Basic</option>')
        expect(markup).toContain('>Advanced</option>')
        expect(markup).toContain('Choose an option.')
    })

    it('supports a compact inline label layout', () => {
        const markup = renderToStaticMarkup(
            createElement(SelectField, {
                label: 'Page size',
                inline: true,
                inlineAlign: 'center',
                value: '25',
                onChange: () => {},
                options: [{ value: '25', label: '25' }],
            })
        )

        expect(markup).toContain('Page size')
        expect(markup).toContain('items-center')
        expect(markup).toContain('<select')
    })
})
