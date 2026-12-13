import { useState } from 'react'
import { Navigate, useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useQueryClient } from '@tanstack/react-query'
import { apiPost, ApiError } from '../api/client'
import { endpoints } from '../api/endpoints'
import { localizeApiError } from '../api/errors'
import {
    FullScreenLoading,
    ServerUnreachable,
} from '../components/auth/MeFallbacks'
import { PasswordPolicy } from '../components/auth/PasswordPolicy'
import { useMe } from '../hooks/useMe'
import { evaluatePassword } from '../lib/passwordPolicy'
import { Alert } from '../components/ui/Alert'
import { Button } from '../components/ui/Button'
import { Form } from '../components/ui/form/Form'
import { TextField } from '../components/ui/form/TextField'
import { Title } from '../components/ui/Title'

/**
 * Forced password-change interstitial: reachable only while
 * `mustChangePassword` is set (guard below redirects otherwise), and the
 * user cannot leave until the change succeeds (the app shell is not
 * rendered here).
 */
export function ChangePasswordPage() {
    const { t } = useTranslation()
    const me = useMe()
    const navigate = useNavigate()
    const queryClient = useQueryClient()

    const [currentPassword, setCurrentPassword] = useState('')
    const [newPassword, setNewPassword] = useState('')
    const [confirmation, setConfirmation] = useState('')
    const [error, setError] = useState<string | null>(null)
    const [pending, setPending] = useState(false)

    const policy = evaluatePassword(newPassword)
    const confirmed = confirmation.length > 0 && confirmation === newPassword
    const canSubmit =
        policy.valid && confirmed && currentPassword.length > 0 && !pending

    if (me.isPending) {
        return <FullScreenLoading />
    }

    if (me.isError) {
        // Same contract as RequireAuth: only an explicit 401 means the
        // session is gone; anything else keeps the user on this page (they
        // still hold a valid cookie) with a retry prompt.
        if (me.error instanceof ApiError && me.error.status === 401) {
            return <Navigate to="/login" replace />
        }
        return <ServerUnreachable onRetry={() => me.refetch()} />
    }

    if (!me.data.mustChangePassword) {
        return <Navigate to="/" replace />
    }

    async function onSubmit() {
        setPending(true)
        setError(null)
        try {
            await apiPost(endpoints.auth.changePassword, {
                currentPassword,
                newPassword,
            })
            await queryClient.invalidateQueries({ queryKey: ['me'] })
            navigate('/', { replace: true })
        } catch (err) {
            setError(localizeApiError(t, err))
        } finally {
            setPending(false)
        }
    }

    return (
        <div className="flex h-svh items-center justify-center bg-bg p-6">
            <div className="w-full max-w-sm rounded-lg border bg-surface p-6 shadow-sm">
                <Title level="h1" className="text-xl">
                    {t('changePassword.title')}
                </Title>
                <Title level="sub" className="mt-1">
                    {t('changePassword.subtitle')}
                </Title>

                <Form onSubmit={onSubmit} pending={pending} className="mt-6">
                    <TextField
                        label={t('changePassword.currentPassword')}
                        type="password"
                        autoComplete="current-password"
                        required
                        value={currentPassword}
                        onChange={(e) => setCurrentPassword(e.target.value)}
                    />

                    <PasswordPolicy
                        password={newPassword}
                        confirmation={confirmation}
                        onPasswordChange={setNewPassword}
                        onConfirmationChange={setConfirmation}
                    />

                    {error && <Alert tone="danger">{error}</Alert>}

                    <Button
                        variant="primary"
                        type="submit"
                        disabled={!canSubmit}
                    >
                        {pending
                            ? t('changePassword.submitting')
                            : t('changePassword.submit')}
                    </Button>
                </Form>
            </div>
        </div>
    )
}
