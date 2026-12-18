import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { ToggleField } from './ToggleField'

describe('ToggleField', () => {
    it('renders an unavailable value as a disabled, non-switch control', () => {
        const markup = renderToStaticMarkup(
            createElement(ToggleField, {
                label: 'Whitelist',
                description: 'Status is unavailable.',
                checked: null,
                onChange: () => {},
            })
        )

        expect(markup).toContain('Status is unavailable.')
        expect(markup).toContain('disabled=""')
        expect(markup).toContain('h-5 w-9')
        expect(markup).not.toContain('role="switch"')
        expect(markup).not.toContain('aria-checked=')
    })

    it('renders a labeled switch with its checked state', () => {
        const markup = renderToStaticMarkup(
            createElement(ToggleField, {
                label: 'Enabled',
                checked: true,
                onChange: () => {},
            })
        )

        expect(markup).toContain('<label')
        expect(markup).toContain('role="switch"')
        expect(markup).toContain('aria-checked="true"')
        expect(markup).toContain('bg-accent')
    })
})
