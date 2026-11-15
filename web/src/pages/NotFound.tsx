import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'

import { buttonClasses } from '../components/ui/buttonClasses'

/**
 * In-shell 404: rendered for the catch-all route, so the sidebar and
 * navigation remain usable ("this page doesn't exist", not "app exploded").
 */
export function NotFound() {
    const { t } = useTranslation()
    return (
        <div className="flex flex-col items-center justify-center gap-3 py-24 text-center">
            <p className="text-6xl font-semibold text-text-muted/40">404</p>
            <h1 className="text-xl font-semibold">
                {t('errors.notFoundTitle')}
            </h1>
            <p className="max-w-md text-sm text-text-muted">
                {t('errors.notFoundBody')}
            </p>
            <Link
                to="/"
                className={buttonClasses({
                    variant: 'primary',
                    className: 'mt-2',
                })}
            >
                {t('common.backToDashboard')}
            </Link>
        </div>
    )
}
