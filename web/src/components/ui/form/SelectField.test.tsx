import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { SelectField } from './SelectField'

describe('SelectField', () => {
    it('renders an accessible labeled select with its options', () => {
        const markup = renderToStaticMarkup(
            createElement(SelectField, {
                label: 'Console palette',
                description: 'Choose log colors.',
                value: 'colorblind',
                options: [
                    { value: 'default', label: 'Default' },
                    { value: 'colorblind', label: 'Colorblind-friendly' },
                ],
            })
        )

        expect(markup).toContain('<label')
        expect(markup).toContain('for="')
        expect(markup).toContain('<select')
        expect(markup).toContain('value="colorblind"')
        expect(markup).toContain('>Default</option>')
        expect(markup).toContain('>Colorblind-friendly</option>')
        expect(markup).toContain('Choose log colors.')
    })
})
