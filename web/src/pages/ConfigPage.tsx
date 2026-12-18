import { useTranslation } from 'react-i18next'

import { HousekeepingPanel } from '../components/config/HousekeepingPanel'
import { ServerSettingsPanel } from '../components/config/ServerSettingsPanel'
import { ServerVersionPanel } from '../components/config/ServerVersionPanel'
import { PanelGrid } from '../components/ui/PanelGrid'
import { Page } from '../components/layout/Page'

/**
 * Configuration page: panels that configure the manager itself. Server
 * version management, server settings and disk housekeeping today; more
 * panels land with later milestones. `PanelGrid` owns the panels' width
 * and placement.
 */
export function ConfigPage() {
    const { t } = useTranslation()

    return (
        <Page title={t('config.title')}>
            <PanelGrid>
                <ServerVersionPanel />
                <ServerSettingsPanel />
                <HousekeepingPanel />
            </PanelGrid>
        </Page>
    )
}
