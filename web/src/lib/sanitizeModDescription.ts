import DOMPurify from 'dompurify'

const ALLOWED_TAGS = [
    'a',
    'blockquote',
    'br',
    'code',
    'div',
    'em',
    'h1',
    'h2',
    'h3',
    'h4',
    'h5',
    'h6',
    'hr',
    'img',
    'li',
    'ol',
    'p',
    'pre',
    'span',
    'strong',
    'u',
    'ul',
]
const ALLOWED_IMAGE_HOSTS = new Set([
    'content.invisioncic.com',
    'moddbcdn.vintagestory.at',
    'mods.vintagestory.at',
])

export function sanitizeModDescription(html: string): string {
    const safeHtml = DOMPurify.sanitize(html, {
        ALLOWED_TAGS,
        ALLOWED_ATTR: ['alt', 'href', 'src', 'title'],
        ALLOW_DATA_ATTR: false,
        ALLOW_ARIA_ATTR: false,
    })
    const parsed = new DOMParser().parseFromString(safeHtml, 'text/html')

    for (const anchor of parsed.querySelectorAll<HTMLAnchorElement>(
        'a[href]'
    )) {
        const href = safeLink(anchor.getAttribute('href') ?? '')
        if (!href) {
            anchor.removeAttribute('href')
            continue
        }
        anchor.href = href
        anchor.target = '_blank'
        anchor.rel = 'noopener noreferrer'
    }

    for (const image of parsed.querySelectorAll<HTMLImageElement>('img[src]')) {
        const src = safeImage(image.getAttribute('src') ?? '')
        if (!src) {
            image.remove()
            continue
        }
        image.src = src
        image.loading = 'lazy'
        image.referrerPolicy = 'no-referrer'
    }

    return parsed.body.innerHTML
}

function safeLink(value: string): string | null {
    if (value.trim().startsWith('#')) return null

    try {
        const url = new URL(value, 'https://mods.vintagestory.at/')
        if (url.protocol === 'mailto:') return url.href
        return url.protocol === 'https:' ? url.href : null
    } catch {
        return null
    }
}

function safeImage(value: string): string | null {
    try {
        const url = new URL(value, 'https://mods.vintagestory.at/')
        if (
            url.protocol !== 'https:' ||
            !ALLOWED_IMAGE_HOSTS.has(url.hostname.toLowerCase())
        )
            return null
        return url.href
    } catch {
        return null
    }
}
