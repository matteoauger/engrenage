import { useState } from 'react'
import { Navigate, useNavigate, useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useQueryClient } from '@tanstack/react-query'
import { apiPost } from '../api/client'
import { endpoints } from '../api/endpoints'
import { localizeApiError } from '../api/errors'
import { useMe } from '../hooks/useMe'
import { LanguageSwitcher } from '../components/language/LanguageSwitcher'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { Form } from '../components/ui/form/Form'
import { TextField } from '../components/ui/form/TextField'
import { Title } from '../components/ui/Title'

/// `from` is user-controllable via ?from=; only in-app paths may pass.
function safeFrom(raw: string | null): string {
    return raw?.startsWith('/') && !raw.startsWith('//') ? raw : '/'
}

export function LoginPage() {
    const { t } = useTranslation()
    const me = useMe()
    const navigate = useNavigate()
    const [searchParams] = useSearchParams()
    const from = safeFrom(searchParams.get('from'))
    const queryClient = useQueryClient()

    const [username, setUsername] = useState('')
    const [password, setPassword] = useState('')
    const [error, setError] = useState<string | null>(null)
    const [pending, setPending] = useState(false)

    // Already signed in? Send the user where they belong.
    if (me.isSuccess) {
        return (
            <Navigate
                to={me.data.mustChangePassword ? '/change-password' : from}
                replace
            />
        )
    }

    async function onSubmit() {
        setPending(true)
        setError(null)
        try {
            await apiPost(endpoints.auth.login, { username, password })
            await queryClient.invalidateQueries({ queryKey: ['me'] })
            navigate(from, { replace: true })
        } catch (err) {
            setError(localizeApiError(t, err))
        } finally {
            setPending(false)
        }
    }

    return (
        <div className="relative flex h-svh items-center justify-center bg-bg p-6">
            {/* Same switcher as the shell header: language is a pre-login
                choice too (the screen it customizes is this one). */}
            <div className="absolute right-4 top-4">
                <LanguageSwitcher />
            </div>
            <div className="w-full max-w-sm rounded-lg border bg-surface p-6 shadow-sm">
                <Title level="h1" className="text-xl">
                    {t('login.title')}
                </Title>
                <Title level="sub" className="mt-1">
                    {t('login.subtitle')}
                </Title>

                <Form onSubmit={onSubmit} pending={pending} className="mt-6">
                    <TextField
                        label={t('login.username')}
                        autoComplete="username"
                        required
                        value={username}
                        onChange={(e) => setUsername(e.target.value)}
                    />
                    <TextField
                        label={t('login.password')}
                        type="password"
                        autoComplete="current-password"
                        required
                        value={password}
                        onChange={(e) => setPassword(e.target.value)}
                    />

                    {error && <Alert tone="danger">{error}</Alert>}

                    <Button variant="primary" type="submit" disabled={pending}>
                        {pending ? t('login.submitting') : t('login.submit')}
                    </Button>
                </Form>
            </div>
        </div>
    )
}
