import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { TextField } from './TextField'

describe('TextField', () => {
    it('applies className to the control and wrapperClassName to the field shell', () => {
        const markup = renderToStaticMarkup(
            createElement(TextField, {
                label: 'Player name',
                className: 'control-class',
                wrapperClassName: 'wrapper-class',
            })
        )

        expect(markup).toContain(
            '<div class="flex flex-col gap-1 wrapper-class">'
        )
        expect(markup).toContain(
            'class="rounded-md border bg-bg px-3 py-2 text-sm outline-none focus:border-accent control-class"'
        )
    })

    it('does not render a wrapper for an unlabeled control', () => {
        const markup = renderToStaticMarkup(
            createElement(TextField, {
                className: 'control-class',
                wrapperClassName: 'wrapper-class',
            })
        )

        expect(markup).not.toContain('wrapper-class')
        expect(markup).toContain('control-class')
    })
})
