/** Typed error carrying the HTTP status so callers can branch on 4xx vs 5xx.
 *  `code` is the backend's stable machine-readable error code (see
 *  crates/engrenage/src/error.rs ErrorCode); absent for transport-level
 *  failures (status 0) or bodies without one. */
export class ApiError extends Error {
    status: number
    code?: string

    constructor(status: number, message: string, code?: string) {
        super(message)
        this.name = 'ApiError'
        this.status = status
        this.code = code
    }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
    let response: Response
    try {
        response = await fetch(path, {
            ...init,
            headers: {
                // Content negotiation only makes sense for bodied requests;
                // bodiless GETs stay headerless.
                ...(init?.body &&
                !(
                    typeof FormData !== 'undefined' &&
                    init.body instanceof FormData
                )
                    ? { 'Content-Type': 'application/json' }
                    : {}),
                ...init?.headers,
            },
        })
    } catch {
        // Network-level failure (backend down, DNS, CORS...).
        throw new ApiError(0, 'network error — backend unreachable')
    }

    if (!response.ok) {
        // Backend error shape: {"error": "message", "code": "..."}
        // (see crates/engrenage/src/error.rs).
        let message = `HTTP ${response.status}`
        let code: string | undefined
        try {
            const body = (await response.json()) as {
                error?: string
                code?: string
            }
            if (body.error) message = body.error
            if (body.code) code = body.code
        } catch {
            // Non-JSON body (proxy, dev server...) — keep the generic message.
        }
        throw new ApiError(response.status, message, code)
    }

    // 204-style responses carry no body; parsing would fail.
    if (response.status === 204) return undefined as T

    // The backend always speaks JSON today, but a future endpoint or
    // a proxy hiccup must not surface to callers as a raw SyntaxError.
    try {
        return (await response.json()) as T
    } catch {
        throw new ApiError(response.status, 'invalid response body')
    }
}

export const apiGet = <T>(path: string): Promise<T> => request<T>(path)

export const apiPost = <T>(path: string, body: unknown): Promise<T> =>
    request<T>(path, {
        method: 'POST',
        // `undefined` bodies stay headerless and payload-less (lifecycle
        // actions carry no parameters).
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    })

export const apiUpload = <T>(path: string, body: FormData): Promise<T> =>
    request<T>(path, { method: 'POST', body })

export const apiPut = <T>(path: string, body: unknown): Promise<T> =>
    request<T>(path, { method: 'PUT', body: JSON.stringify(body) })

export const apiPatch = <T>(path: string, body: unknown): Promise<T> =>
    request<T>(path, { method: 'PATCH', body: JSON.stringify(body) })

export const apiDelete = <T>(path: string, body?: unknown): Promise<T> =>
    request<T>(path, {
        method: 'DELETE',
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    })
