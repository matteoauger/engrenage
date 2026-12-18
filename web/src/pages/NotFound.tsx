import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'

import { buttonClasses } from '../components/ui/buttonClasses'
import { StatusMessage } from '../components/ui/StatusMessage'

/**
 * In-shell 404: rendered for the catch-all route, so the sidebar and
 * navigation remain usable ("this page doesn't exist", not "app exploded").
 */
export function NotFound() {
    const { t } = useTranslation()
    return (
        <StatusMessage
            status="404"
            title={t('errors.notFoundTitle')}
            description={t('errors.notFoundBody')}
            className="py-24"
        >
            <Link
                to="/"
                className={buttonClasses({
                    variant: 'primary',
                    className: 'mt-2',
                })}
            >
                {t('common.backToDashboard')}
            </Link>
        </StatusMessage>
    )
}
