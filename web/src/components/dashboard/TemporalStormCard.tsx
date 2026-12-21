import { useTranslation } from 'react-i18next'

import type { ServerMetricsResponse } from '../../api/types'
import { isUpcomingStormImminent } from '../../lib/temporalStorm'
import { Chip } from '../ui/Chip'
import { Panel } from '../ui/Panel'

type Storm = ServerMetricsResponse['temporalStorm']

export function TemporalStormCard({
    storm,
    freshness,
}: {
    storm: Storm
    freshness?: string
}) {
    const { t } = useTranslation()
    const active = storm?.value.state === 'active'
    const imminent = storm ? isUpcomingStormImminent(storm.value) : false

    return (
        <Panel
            title={t(
                active
                    ? 'dashboard.temporalStormActiveCard'
                    : 'dashboard.temporalStormCard'
            )}
            contentClassName="mt-3"
            headerRight={
                storm && (
                    <Chip
                        tone={
                            active ? 'danger' : imminent ? 'warning' : 'neutral'
                        }
                    >
                        {t(
                            active
                                ? 'dashboard.stormActiveStatus'
                                : imminent
                                  ? 'dashboard.stormSoonStatus'
                                  : 'dashboard.stormUpcomingStatus'
                        )}
                    </Chip>
                )
            }
        >
            <p className="break-words font-mono text-2xl font-semibold tabular-nums text-text">
                {storm
                    ? imminent
                        ? t('dashboard.stormImminent')
                        : `${storm.value.days.toFixed(1)} ${t('dashboard.inGameDays')}`
                    : '—'}
            </p>
            {storm && (
                <p className="mt-1 text-xs text-text-muted">
                    {t(
                        active
                            ? 'dashboard.stormActive'
                            : 'dashboard.stormUpcoming'
                    )}
                    {freshness && ` · ${freshness}`}
                </p>
            )}
        </Panel>
    )
}
