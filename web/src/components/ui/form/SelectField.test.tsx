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
})
