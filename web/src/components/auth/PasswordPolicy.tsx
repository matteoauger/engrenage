import { useTranslation } from 'react-i18next'
import {
    evaluatePassword,
    MAX_PASSWORD_LENGTH,
    type PasswordStrength,
} from '../../lib/passwordPolicy'
import { cn } from '../../lib/cn'

const STRENGTH_STYLES: Record<
    PasswordStrength,
    { key: string; className: string }
> = {
    weak: {
        key: 'passwordRequirements.strengthWeak',
        className: 'text-danger',
    },
    fair: {
        key: 'passwordRequirements.strengthFair',
        className: 'text-warning',
    },
    good: {
        key: 'passwordRequirements.strengthGood',
        className: 'text-success',
    },
}

function CheckItem({ met, label }: { met: boolean; label: string }) {
    return (
        <li
            className={cn(
                'flex items-center gap-1.5 text-xs',
                met ? 'text-success' : 'text-text-muted'
            )}
        >
            <span aria-hidden="true">{met ? '✓' : '✗'}</span>
            {label}
        </li>
    )
}

/**
 * New-password fields with the live interactive policy: requirement
 * checklist, strength hint and confirm-field match/mismatch.
 *
 * Reusable for any credential-creation flow (change-password here, admin
 * user creation in M4). The parent owns the state; submit gating is done by
 * the parent via `evaluatePassword(password).valid && password === confirmation`.
 */
export function PasswordPolicy({
    password,
    confirmation,
    onPasswordChange,
    onConfirmationChange,
}: {
    password: string
    confirmation: string
    onPasswordChange: (value: string) => void
    onConfirmationChange: (value: string) => void
}) {
    const { t } = useTranslation()
    const policy = evaluatePassword(password)
    const mismatch = confirmation.length > 0 && confirmation !== password
    const strength = STRENGTH_STYLES[policy.strength]

    return (
        <div className="flex flex-col gap-4">
            <div className="flex flex-col gap-1">
                <label htmlFor="new-password" className="text-sm font-medium">
                    {t('changePassword.newPassword')}
                </label>
                <input
                    id="new-password"
                    type="password"
                    autoComplete="new-password"
                    required
                    value={password}
                    onChange={(e) => onPasswordChange(e.target.value)}
                    className="rounded-md border bg-bg px-3 py-2 text-sm outline-none focus:border-accent"
                />
            </div>
            <div className="flex flex-col gap-1">
                <label
                    htmlFor="confirm-password"
                    className="text-sm font-medium"
                >
                    {t('changePassword.confirmPassword')}
                </label>
                <input
                    id="confirm-password"
                    type="password"
                    autoComplete="new-password"
                    required
                    value={confirmation}
                    onChange={(e) => onConfirmationChange(e.target.value)}
                    className={cn(
                        'rounded-md border bg-bg px-3 py-2 text-sm outline-none focus:border-accent',
                        mismatch && 'border-danger focus:border-danger'
                    )}
                />
                {mismatch && (
                    <p className="text-xs text-danger">
                        {t('changePassword.mismatch')}
                    </p>
                )}
            </div>

            <ul
                className="flex flex-col gap-1"
                aria-label={t('passwordRequirements.ariaLabel')}
            >
                <CheckItem
                    met={policy.minLengthMet}
                    label={t('passwordRequirements.minLength')}
                />
                <CheckItem
                    met={policy.maxLengthMet}
                    label={t('passwordRequirements.maxLength', {
                        max: MAX_PASSWORD_LENGTH,
                    })}
                />
                <CheckItem
                    met={policy.notCommon}
                    label={t('passwordRequirements.notCommon')}
                />
            </ul>
            {password.length > 0 && (
                <p className={cn('text-xs', strength.className)}>
                    {t(strength.key)}
                </p>
            )}
        </div>
    )
}
