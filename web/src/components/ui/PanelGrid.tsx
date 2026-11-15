import type { ReactNode } from 'react'

/**
 * Layout for page-level panels: constrained width, responsive columns —
 * stacked below `xl`, two columns on large screens. Children are expected
 * to be `Panel` cards; the grid owns their width and placement so pages
 * never hand-tune card sizes. `items-start` keeps each card at its natural
 * height: a tall table in one panel must not stretch its row neighbor.
 */
export function PanelGrid({ children }: { children: ReactNode }) {
    return (
        <div className="grid max-w-6xl items-start gap-6 xl:grid-cols-2">
            {children}
        </div>
    )
}
